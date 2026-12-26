//! Edit Theme Color: the Space's theme editor the AppKit interface shows in a popover beside the sidebar
//! (`BrowserSpaceThemeEditorViewController`), 356 by 508 pt on a card of the theme's dark color: a color pad whose
//! angle is hue and distance lightness, with a knob for each color; buttons for the backing (automatic, light,
//! dark) and for adding and removing a color; five pages of preset swatches; the intensity slider, a wave; and the
//! texture dial. Every change applies to the window at once; the theme math is the Rust core's (`space_theme`).

use std::sync::Arc;

use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding, LineCap, LineJoin, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, RenderImage, Rgba, Role,
    SharedString, StrokeOptions, Window, canvas, div, fill, point, prelude::*, px, size, svg,
};
use openarc_core::{
    import::sidebar::CoreThemeColor,
    space_theme::{
        self as core_theme, CoreSpaceTheme, CoreThemeHueName, CoreThemeMode, CoreThemeShade, CoreThemeSwatch,
        CoreThemeTexture, CoreThemeWheel,
    },
};

use crate::clock::Instant;
use crate::ui::settings::ts;
use crate::ui::{
    motion::{Animated, Curve, reduce_motion},
    space_theme,
    symbols::{Weight, symbol},
    theme,
};

gpui::actions!(theme_editor, [UndoThemeEdit, DismissThemeEditor]);

const KEY_CONTEXT: &str = "ThemeEditor";

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(super::keys(format!("{}-z", super::primary_modifier())), UndoThemeEdit, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", DismissThemeEditor, Some(KEY_CONTEXT)),
    ]
}

pub const WIDTH: Pixels = px(356.);
pub const HEIGHT: Pixels = px(508.);
/// The popover's room around its card for the shadow, past which the system keeps it on screen.
pub const MARGIN: f32 = 13.;
/// How far the popover's card sits from the sidebar's edge it points at.
pub const GAP: f32 = 14.;
/// The point beside the sidebar the popover centers on, from the window's top.
pub const ANCHOR_Y: f32 = 99.;

const PAD: f32 = 8.;
const PAD_SIZE: f32 = 340.;
const BUTTON: f32 = 32.;
const MODE_XS: [f32; 3] = [122., 162., 202.];
const MODE_Y: f32 = 32.;
const EDIT_XS: [f32; 2] = [142., 182.];
const EDIT_Y: f32 = 300.;
const ARROW_XS: [f32; 2] = [8.5, 315.5];
const PRESET_Y: f32 = 364.;
const CLIP_X: f32 = 40.5;
const CLIP_WIDTH: f32 = 275.;
const SWATCH_FIRST_X: f32 = 7.5;
const SWATCH_STRIDE: f32 = 29.5;
const SWATCH: f32 = 24.;
const SLIDER: [f32; 4] = [18., 430., 224., 44.];
const SLIDER_PADDING: f32 = 8.;
const SLIDER_TRAVEL: f32 = 208.;
const WAVE_PERIOD: f32 = 37.4;
const WAVE_AMPLITUDE: f32 = 15.;
const DIAL: [f32; 4] = [258., 412., 80., 80.];
const DIAL_DOTS: usize = core_theme::DIAL_STEPS as usize;
const DIAL_RADIUS: f32 = 34.;
const UNDO_LIMIT: usize = 30;

#[derive(Clone, Debug, PartialEq)]
pub enum ThemeEditorEvent {
    /// The theme as it is now; `commit` once a gesture has ended, when it is saved.
    Changed {
        theme: CoreSpaceTheme,
        commit: bool,
    },
    Dismissed,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    /// A knob held with this pointer offset, or the key color jumping where the pad was pressed.
    Pad {
        index: u32,
        dx: f32,
        dy: f32,
    },
    Slider,
    Dial {
        from_center: bool,
        moved: bool,
    },
}

pub struct ThemeEditor {
    theme: CoreSpaceTheme,
    undo: Vec<CoreSpaceTheme>,
    presets: Vec<Vec<(CoreThemeSwatch, Arc<RenderImage>, SharedString)>>,
    page: usize,
    page_offset: Animated,
    knob_from: Vec<(f32, f32)>,
    knob_motion: Animated,
    knobs_hovered: bool,
    drag: Option<Drag>,
    hovered_swatch: Option<(usize, usize)>,
    pressed_swatch: Option<(usize, usize)>,
    slider_hovered: bool,
    /// While the slider is used, its wave drifts: the phase it had and when it started moving.
    wave: (f32, Option<Instant>),
    dial_center_hovered: bool,
    scroll_remainder: f32,
    focus: FocusHandle,
}

impl EventEmitter<ThemeEditorEvent> for ThemeEditor {}

impl Focusable for ThemeEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The editor's theme when the Space has none, as `BrowserSpaceTheme()`.
fn empty_theme() -> CoreSpaceTheme {
    CoreSpaceTheme {
        colors: Vec::new(),
        wheel: CoreThemeWheel::Complementary,
        lightness_at_center: 0.4,
        saturation: 0.8,
        intensity: 1.,
        noise: 0.,
        texture: CoreThemeTexture::Grain,
        mode: CoreThemeMode::Automatic,
        light_backdrop: false,
        pad_position: None,
    }
}

fn rgba(color: &CoreThemeColor, alpha: f32) -> Rgba {
    Rgba { r: color.red as f32, g: color.green as f32, b: color.blue as f32, a: alpha }
}

fn white(alpha: f32) -> Rgba {
    Rgba { r: 1., g: 1., b: 1., a: alpha }
}

/// Where each color's knob sits on the pad, from its top left.
fn knob_positions(theme: &CoreSpaceTheme) -> Vec<(f32, f32)> {
    core_theme::pad_positions(theme)
        .into_iter()
        .map(|p| (PAD_SIZE / 2. + p.x as f32, PAD_SIZE / 2. + p.y as f32))
        .collect()
}

/// A swatch's circle: its colors from top left to bottom right, as `NSGradient` draws them at -45°.
fn swatch_image(colors: &[CoreThemeColor]) -> Arc<RenderImage> {
    const SCALE: f32 = 2.;
    let side = (SWATCH * SCALE) as u32;
    let radius = SWATCH * SCALE / 2.;
    let pixels = (0..side).flat_map(|y| (0..side).map(move |x| (x, y))).map(|(x, y)| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let coverage = (radius - ((fx - radius).powi(2) + (fy - radius).powi(2)).sqrt() + 0.5).clamp(0., 1.);
        let t = ((fx + fy) / (2. * side as f32)).clamp(0., 1.);
        let [r, g, b] = match colors.len() {
            0 => [0.; 3],
            1 => [colors[0].red as f32, colors[0].green as f32, colors[0].blue as f32],
            count => {
                let scaled = t * (count - 1) as f32;
                let index = (scaled.floor() as usize).min(count - 2);
                let local = scaled - index as f32;
                let (a, b) = (&colors[index], &colors[index + 1]);
                let mix = |p: f64, q: f64| (p as f32) + ((q - p) as f32) * local;
                [mix(a.red, b.red), mix(a.green, b.green), mix(a.blue, b.blue)]
            }
        };
        [r * coverage, g * coverage, b * coverage, coverage]
    });
    space_theme::to_image(side, side, pixels)
}

/// A color's plain name, as a screen reader says it: "Light Blue".
pub(crate) fn spoken_name(color: &CoreThemeColor) -> String {
    let name = core_theme::color_name(color.clone());
    let base = match name.hue {
        CoreThemeHueName::White => ts("browser.color.white"),
        CoreThemeHueName::Black => ts("browser.color.black"),
        CoreThemeHueName::Gray => ts("browser.color.gray"),
        CoreThemeHueName::Orange => ts("browser.color.orange"),
        CoreThemeHueName::Yellow => ts("browser.color.yellow"),
        CoreThemeHueName::Green => ts("browser.color.green"),
        CoreThemeHueName::Teal => ts("browser.color.teal"),
        CoreThemeHueName::Blue => ts("browser.color.blue"),
        CoreThemeHueName::Purple => ts("browser.color.purple"),
        CoreThemeHueName::Pink => ts("browser.color.pink"),
        CoreThemeHueName::Red => ts("browser.color.red"),
    };
    match name.shade {
        CoreThemeShade::Plain => base.to_owned(),
        CoreThemeShade::Light => crate::ui::settings::tf("browser.color.light", &[base]),
        CoreThemeShade::Dark => crate::ui::settings::tf("browser.color.dark", &[base]),
    }
}

/// Names joined as a list is: "Red", "Red and Blue", "Red, Blue, and Green".
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => crate::ui::settings::tf("browser.list.pair", &[one, two]),
        [rest @ .., last] => {
            let separator = crate::ui::settings::t("browser.list.separator");
            crate::ui::settings::tf("browser.list.end", &[&rest.join(&separator), last])
        }
    }
}

/// The knob under a point of the pad: the key knob 24.5 pt around its center, the others 15 pt.
fn knob_at(theme: &CoreSpaceTheme, (x, y): (f32, f32)) -> Option<usize> {
    knob_positions(theme).into_iter().enumerate().find_map(|(index, (knob_x, knob_y))| {
        let radius = if index == 0 { 24.5 } else { 15. };
        ((knob_x - x).hypot(knob_y - y) <= radius).then_some(index)
    })
}

/// The dial's strength at a point of the editor: one turn from the top is full strength. Near the top it stays on
/// the side the dial is on, not the far end.
fn dial_noise(noise: f64, (x, y): (f32, f32)) -> f64 {
    let (center_x, center_y) = (DIAL[0] + DIAL[2] / 2., DIAL[1] + DIAL[3] / 2.);
    core_theme::dial_noise(noise, f64::from(x - center_x), f64::from(y - center_y))
}

fn inside(point: (f32, f32), [x, y, width, height]: [f32; 4]) -> bool {
    point.0 >= x && point.0 < x + width && point.1 >= y && point.1 < y + height
}

impl ThemeEditor {
    pub fn new(theme: Option<CoreSpaceTheme>, cx: &mut Context<Self>) -> Self {
        let presets = core_theme::presets()
            .into_iter()
            .map(|page| {
                page.into_iter()
                    .map(|swatch| {
                        let colors = core_theme::colors(swatch.key.clone(), swatch.color_count as i64, swatch.wheel);
                        let mut names = Vec::<String>::new();
                        for name in colors.iter().map(spoken_name) {
                            if !names.contains(&name) {
                                names.push(name);
                            }
                        }
                        let image = swatch_image(&colors);
                        (swatch, image, joined(&names).into())
                    })
                    .collect()
            })
            .collect();
        Self {
            theme: theme.unwrap_or_else(empty_theme),
            undo: Vec::new(),
            presets,
            page: 0,
            page_offset: Animated::new(0.),
            knob_from: Vec::new(),
            knob_motion: Animated::new(1.),
            knobs_hovered: false,
            drag: None,
            hovered_swatch: None,
            pressed_swatch: None,
            slider_hovered: false,
            wave: (0., None),
            dial_center_hovered: false,
            scroll_remainder: 0.,
            focus: cx.focus_handle(),
        }
    }

    pub fn theme(&self) -> &CoreSpaceTheme {
        &self.theme
    }

    fn push_undo(&mut self) {
        self.undo.push(self.theme.clone());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
    }

    fn apply(&mut self, commit: bool, change: impl FnOnce(&mut CoreSpaceTheme), cx: &mut Context<Self>) {
        change(&mut self.theme);
        cx.emit(ThemeEditorEvent::Changed { theme: self.theme.clone(), commit });
        cx.notify();
    }

    /// The knobs glide to their next places, as a chosen swatch or a press away from them moves them.
    fn animate_knobs(&mut self) {
        self.knob_from = self.shown_knobs();
        self.knob_motion.jump(0.);
        self.knob_motion.set(1., Curve::STANDARD);
    }

    fn shown_knobs(&self) -> Vec<(f32, f32)> {
        let progress = self.knob_motion.value();
        knob_positions(&self.theme)
            .into_iter()
            .enumerate()
            .map(|(index, (x, y))| match self.knob_from.get(index) {
                Some(&(from_x, from_y)) if progress < 1. => {
                    (from_x + (x - from_x) * progress, from_y + (y - from_y) * progress)
                }
                _ => (x, y),
            })
            .collect()
    }

    fn undo(&mut self, _: &UndoThemeEdit, _: &mut Window, cx: &mut Context<Self>) {
        let Some(previous) = self.undo.pop() else { return };
        self.theme = previous;
        cx.emit(ThemeEditorEvent::Changed { theme: self.theme.clone(), commit: true });
        cx.notify();
    }

    fn dismiss(&mut self, _: &DismissThemeEditor, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(ThemeEditorEvent::Dismissed);
    }

    fn choose_mode(&mut self, mode: CoreThemeMode, cx: &mut Context<Self>) {
        self.push_undo();
        self.apply(true, |theme| theme.mode = mode, cx);
    }

    fn add_or_remove(&mut self, add: bool, cx: &mut Context<Self>) {
        if (add && !(self.can_add())) || (!add && self.theme.colors.is_empty()) {
            return;
        }
        self.push_undo();
        self.apply(
            true,
            |theme| {
                *theme = if add {
                    core_theme::adding_color(theme.clone())
                } else {
                    core_theme::removing_color(theme.clone())
                }
            },
            cx,
        );
    }

    fn can_add(&self) -> bool {
        !self.theme.colors.is_empty() && self.theme.colors.len() < core_theme::MAXIMUM_COLORS
    }

    fn choose_swatch(&mut self, swatch: CoreThemeSwatch, cx: &mut Context<Self>) {
        self.push_undo();
        self.animate_knobs();
        self.apply(true, |theme| *theme = core_theme::choosing_swatch(theme.clone(), swatch), cx);
    }

    fn show_page(&mut self, page: isize, cx: &mut Context<Self>) {
        let clamped = page.clamp(0, self.presets.len() as isize - 1) as usize;
        if clamped == self.page {
            return;
        }
        self.page = clamped;
        self.page_offset.set(clamped as f32, Curve::Bezier { duration: 0.25, x1: 0.25, y1: 0.1, x2: 0.25, y2: 1. });
        cx.notify();
    }

    // MARK: Pointer

    fn knob_at(&self, point: (f32, f32)) -> Option<usize> {
        knob_at(&self.theme, point)
    }

    fn move_key(&mut self, index: u32, (x, y): (f32, f32), commit: bool, cx: &mut Context<Self>) {
        let x = x.clamp(0., PAD_SIZE) - PAD_SIZE / 2.;
        let y = y.clamp(0., PAD_SIZE) - PAD_SIZE / 2.;
        self.apply(commit, |theme| *theme = core_theme::drag_knob(theme.clone(), index, x as f64, y as f64), cx);
    }

    fn slider_value(x: f32) -> f64 {
        (((x - SLIDER[0] - SLIDER_PADDING) / SLIDER_TRAVEL).clamp(0., 1.)) as f64
    }

    fn dial_center() -> (f32, f32) {
        (DIAL[0] + DIAL[2] / 2., DIAL[1] + DIAL[3] / 2.)
    }

    fn in_dial_center((x, y): (f32, f32)) -> bool {
        let (center_x, center_y) = Self::dial_center();
        (x - center_x).hypot(y - center_y) <= 20.
    }

    fn dial_noise(&self, point: (f32, f32)) -> f64 {
        dial_noise(self.theme.noise, point)
    }

    fn adjust(&mut self, value: f64, dial: bool, commit: bool, cx: &mut Context<Self>) {
        let previous = if dial { self.theme.noise } else { self.theme.intensity };
        if previous == value && !commit {
            return;
        }
        #[cfg(target_os = "macos")]
        if core_theme::crossed_tick(previous, value, dial)
            && openarc_native::defaults_bool(crate::ui::settings::prefs::key::HAPTIC_FEEDBACK, true)
        {
            openarc_native::haptic_level_change();
        }
        self.apply(commit, |theme| if dial { theme.noise = value } else { theme.intensity = value }, cx);
    }

    fn scroll_dial(&mut self, event: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        if self.theme.colors.is_empty() {
            return;
        }
        if event.touch_phase == gpui::TouchPhase::Started {
            self.scroll_remainder = 0.;
        }
        let delta = event.delta.pixel_delta(px(12.));
        self.scroll_remainder += (f32::from(delta.x) + f32::from(delta.y)) / 12.;
        let ticks = self.scroll_remainder as i32;
        if ticks == 0 {
            return;
        }
        self.scroll_remainder -= ticks as f32;
        self.push_undo();
        self.adjust(core_theme::scroll_noise(self.theme.noise, ticks), true, true, cx);
    }

    fn mouse_down(&mut self, point: (f32, f32), cx: &mut Context<Self>) {
        let enabled = !self.theme.colors.is_empty();
        if inside(point, [PAD, PAD, PAD_SIZE, PAD_SIZE]) && !self.on_button(point) {
            let pad_point = (point.0 - PAD, point.1 - PAD);
            self.push_undo();
            // Grabbing a knob keeps its offset; anywhere else, the key color jumps there.
            if let Some(index) = self.knob_at(pad_point) {
                self.knob_motion.jump(1.);
                let (key_x, key_y) = knob_positions(&self.theme)[index];
                self.drag = Some(Drag::Pad { index: index as u32, dx: key_x - pad_point.0, dy: key_y - pad_point.1 });
            } else {
                self.drag = Some(Drag::Pad { index: 0, dx: 0., dy: 0. });
                if enabled {
                    self.animate_knobs();
                }
                self.move_key(0, pad_point, false, cx);
            }
        } else if inside(point, SLIDER) && enabled {
            self.push_undo();
            self.drag = Some(Drag::Slider);
            self.start_wave();
            let value = Self::slider_value(point.0);
            self.adjust(value, false, false, cx);
        } else if inside(point, DIAL) && enabled {
            let from_center = Self::in_dial_center(point);
            if !from_center {
                self.push_undo();
                self.adjust(self.dial_noise(point), true, false, cx);
            }
            self.drag = Some(Drag::Dial { from_center, moved: false });
        }
    }

    fn on_button(&self, point: (f32, f32)) -> bool {
        MODE_XS.iter().any(|&x| inside(point, [x, MODE_Y, BUTTON, BUTTON]))
            || EDIT_XS.iter().any(|&x| inside(point, [x, EDIT_Y, BUTTON, BUTTON]))
    }

    fn mouse_move(&mut self, point: (f32, f32), cx: &mut Context<Self>) {
        let pad_point = (point.0 - PAD, point.1 - PAD);
        match self.drag {
            Some(Drag::Pad { index, dx, dy }) => {
                self.knob_motion.jump(1.);
                self.move_key(index, (pad_point.0 + dx, pad_point.1 + dy), false, cx);
            }
            Some(Drag::Slider) => {
                let value = Self::slider_value(point.0);
                self.adjust(value, false, false, cx);
            }
            Some(Drag::Dial { from_center, moved }) => {
                if from_center && !moved {
                    if Self::in_dial_center(point) {
                        return;
                    }
                    self.push_undo();
                }
                self.drag = Some(Drag::Dial { from_center, moved: true });
                let noise = self.dial_noise(point);
                self.adjust(noise, true, false, cx);
            }
            None => {
                let knobs = inside(point, [PAD, PAD, PAD_SIZE, PAD_SIZE]) && self.knob_at(pad_point).is_some();
                let slider = inside(point, SLIDER);
                let dial = inside(point, DIAL) && Self::in_dial_center(point);
                if knobs != self.knobs_hovered || dial != self.dial_center_hovered || slider != self.slider_hovered {
                    self.knobs_hovered = knobs;
                    self.dial_center_hovered = dial;
                    if slider != self.slider_hovered {
                        self.slider_hovered = slider;
                        if slider { self.start_wave() } else { self.stop_wave() }
                    }
                    cx.notify();
                }
            }
        }
    }

    fn mouse_up(&mut self, point: (f32, f32), cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        match drag {
            Drag::Pad { index, dx, dy } => {
                let pad_point = (point.0 - PAD, point.1 - PAD);
                self.move_key(index, (pad_point.0 + dx, pad_point.1 + dy), true, cx);
                self.knobs_hovered = self.knob_at(pad_point).is_some();
            }
            Drag::Slider => {
                if !self.slider_hovered {
                    self.stop_wave();
                }
                let value = Self::slider_value(point.0);
                self.adjust(value, false, true, cx);
            }
            Drag::Dial { from_center, moved } => {
                if from_center && !moved && Self::in_dial_center(point) {
                    self.push_undo();
                    self.apply(
                        true,
                        |theme| {
                            if theme.noise == 0. {
                                theme.noise = 0.8;
                            } else {
                                theme.texture = match theme.texture {
                                    CoreThemeTexture::Grain => CoreThemeTexture::Sand,
                                    CoreThemeTexture::Sand => CoreThemeTexture::Denim,
                                    CoreThemeTexture::Denim => CoreThemeTexture::Tweed,
                                    CoreThemeTexture::Tweed => CoreThemeTexture::Grain,
                                };
                            }
                        },
                        cx,
                    );
                } else {
                    let noise = self.dial_noise(point);
                    self.adjust(noise, true, true, cx);
                }
            }
        }
    }

    fn start_wave(&mut self) {
        if self.wave.1.is_none() && !reduce_motion() {
            self.wave.1 = Some(Instant::now());
        }
    }

    fn stop_wave(&mut self) {
        if matches!(self.drag, Some(Drag::Slider)) || self.slider_hovered {
            return;
        }
        self.wave = (self.wave_phase(), None);
    }

    /// The wave's phase: it drifts 0.05 a frame at 60 frames a second while the slider is in use.
    fn wave_phase(&self) -> f32 {
        self.wave.0 + self.wave.1.map_or(0., |start| start.elapsed().as_secs_f32() * 3.)
    }

    // MARK: Drawing

    fn glyph_button(
        &self,
        id: &'static str,
        label: &'static str,
        symbol_name: &'static str,
        point_size: f32,
        origin: (f32, f32),
        selected: bool,
        enabled: bool,
        shows_hover: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let icon = symbol(symbol_name, point_size, Weight::Semibold);
        div()
            .id(id)
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(label)
            .when(selected, |button| button.aria_toggled(gpui::Toggled::True))
            .when(!enabled, |button| button.aria_disabled(true))
            .absolute()
            .left(px(origin.0))
            .top(px(origin.1))
            .size(px(BUTTON))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .opacity(if enabled { 1. } else { 0.33 })
            .when(selected, |button| button.bg(white(0.11)))
            .when(enabled && shows_hover && !selected, |button| button.hover(|style| style.bg(white(0.11))))
            .when(enabled, |button| button.active(|style| style.opacity(0.7)))
            .child(svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(white(0.5)))
    }

    fn render_pad(&self) -> impl IntoElement {
        let knobs = self.shown_knobs();
        let mut pad = div()
            .id("browser.space-theme.pad")
            .role(Role::Group)
            .accessibility_id("browser.space-theme.pad")
            .aria_label(crate::ui::settings::strings::t("browser.space.theme.empty"))
            .when(!self.theme.colors.is_empty(), |pad| {
                // The colors picked, the key one first.
                let hex = |color| {
                    let Rgba { r, g, b, .. } = rgba(color, 1.);
                    let [r, g, b] = [r, g, b].map(|channel| (channel * 255.).round() as u8);
                    format!("#{r:02X}{g:02X}{b:02X}")
                };
                pad.aria_value(self.theme.colors.iter().map(hex).collect::<Vec<_>>().join(", "))
            })
            .absolute()
            .left(px(PAD))
            .top(px(PAD))
            .size(px(PAD_SIZE))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(white(0.045))
            .child(
                canvas(
                    |_, _, _| {},
                    |bounds: Bounds<Pixels>, _, window, _| {
                        // A 1 pt oval at a 1.5 pt column: on a 1x display it falls between two pixels, which an
                        // antialiased oval shares; GPUI snaps a quad to whole pixels, so there the dot is drawn as
                        // a pixel-wide quad on each side, each with its share of the oval's coverage.
                        let scale = window.scale_factor();
                        let pixel = 1. / scale;
                        let mut y = 1.;
                        while y < PAD_SIZE {
                            let mut x = 1.5;
                            while x < PAD_SIZE {
                                let left = (f32::from(bounds.origin.x) + x) * scale;
                                let fraction = left - left.floor();
                                let top = bounds.origin.y + px(y);
                                if (0.05..0.95).contains(&fraction) {
                                    let column = left.floor() / scale;
                                    for (offset, share) in [(0., 1. - fraction), (pixel, fraction)] {
                                        window.paint_quad(fill(
                                            Bounds::new(point(px(column + offset), top), size(px(pixel), px(1.))),
                                            white(0.4 * std::f32::consts::FRAC_PI_4 * share),
                                        ));
                                    }
                                } else {
                                    window.paint_quad(
                                        fill(
                                            Bounds::new(bounds.origin + point(px(x), px(y)), size(px(1.), px(1.))),
                                            white(0.4),
                                        )
                                        .corner_radii(px(0.5)),
                                    );
                                }
                                x += 5.;
                            }
                            y += 5.;
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        if self.theme.colors.is_empty() {
            pad = pad.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(PAD_SIZE / 2. - 12.))
                    .w(px(PAD_SIZE))
                    .h(px(20.))
                    .flex()
                    .justify_center()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(white(0.92))
                    .child(crate::ui::settings::strings::t("browser.space.theme.empty")),
            );
        }
        // The key knob on top, the others under it.
        for (index, (x, y)) in knobs.into_iter().enumerate().rev() {
            let is_key = index == 0;
            let grow = if self.knobs_hovered && is_key { 49. / 45. } else { 1. };
            let inner = if is_key { 40. } else { 24. } * grow;
            let outer = if is_key { 45. } else { 27. } * grow;
            let ring = if is_key { 5. } else { 3. } * grow;
            let color = rgba(&self.theme.colors[index], 1.);
            pad = pad
                .child(
                    div()
                        .absolute()
                        .left(px(x - inner / 2.))
                        .top(px(y - inner / 2.))
                        .size(px(inner))
                        .rounded_full()
                        .bg(color),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x - outer / 2.))
                        .top(px(y - outer / 2.))
                        .size(px(outer))
                        .rounded_full()
                        .border(px(ring))
                        .border_color(white(1.)),
                );
        }
        pad
    }

    fn render_presets(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let offset = self.page_offset.value();
        let mut row = div()
            .id("browser.space-theme.presets")
            .absolute()
            .left(px(CLIP_X))
            .top(px(PRESET_Y))
            .w(px(CLIP_WIDTH))
            .h(px(BUTTON))
            .overflow_hidden();
        for (page_index, page) in self.presets.iter().enumerate() {
            for (index, (swatch, image, name)) in page.iter().enumerate() {
                let key = (page_index, index);
                let scale = if self.pressed_swatch == Some(key) {
                    0.94
                } else if self.hovered_swatch == Some(key) {
                    1.12
                } else {
                    1.
                };
                let x = (page_index as f32 - offset) * CLIP_WIDTH + SWATCH_FIRST_X + index as f32 * SWATCH_STRIDE;
                let id = SharedString::from(format!("browser.space-theme.swatch.{page_index}.{index}"));
                let swatch = swatch.clone();
                let pressed = swatch.clone();
                let editor = cx.entity().downgrade();
                row = row.child(
                    div()
                        .scale_content(scale)
                        .id(id.clone())
                        .role(Role::Button)
                        .accessibility_id(id)
                        .aria_label(name.clone())
                        .absolute()
                        .left(px(x))
                        .top(px(4.))
                        .size(px(SWATCH))
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.hovered_swatch = Some(key);
                            } else if this.hovered_swatch == Some(key) {
                                this.hovered_swatch = None;
                                if this.pressed_swatch == Some(key) {
                                    this.pressed_swatch = None;
                                }
                            }
                            cx.notify();
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.pressed_swatch = Some(key);
                                cx.notify();
                            }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pressed_swatch = None;
                            this.choose_swatch(swatch.clone(), cx);
                        }))
                        // A press from assistive technology chooses it even on a page out of view, where a click at
                        // its center would land on something else.
                        .on_a11y_action(gpui::accesskit::Action::Click, move |_, _, cx| {
                            editor.update(cx, |this, cx| this.choose_swatch(pressed.clone(), cx)).ok();
                        })
                        .child(gpui::img(image.clone()).absolute().size_full())
                        .child(div().absolute().size_full().rounded_full().border(px(2.)).border_color(Rgba {
                            r: 0.,
                            g: 0.,
                            b: 0.,
                            a: 0.1,
                        })),
                );
            }
        }
        row
    }

    fn render_slider(&self) -> impl IntoElement {
        let enabled = !self.theme.colors.is_empty();
        let value = self.theme.intensity as f32;
        let phase = self.wave_phase();
        div()
            .id("browser.space-theme.intensity")
            .role(Role::Slider)
            .accessibility_id("browser.space-theme.intensity")
            .aria_label(crate::ui::settings::strings::t("browser.space.theme.intensity"))
            .aria_value(format!("{:.0}%", value * 100.))
            .when(!enabled, |slider| slider.aria_disabled(true))
            .absolute()
            .left(px(SLIDER[0]))
            .top(px(SLIDER[1]))
            .w(px(SLIDER[2]))
            .h(px(SLIDER[3]))
            .opacity(if enabled { 1. } else { 0.6 })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window, _| {
                        let origin = bounds.origin;
                        let (width, height) = (SLIDER[2], SLIDER[3]);
                        let mid = height / 2.;
                        window.paint_quad(
                            fill(
                                Bounds::new(origin + point(px(0.), px(mid - 8.)), size(px(width), px(16.))),
                                white(0.075),
                            )
                            .corner_radii(px(8.)),
                        );
                        let amplitude = if enabled { WAVE_AMPLITUDE * (0.15 + 0.85 * value) } else { WAVE_AMPLITUDE };
                        let wave = || {
                            let mut path = PathBuilder::stroke(px(5.)).with_style(PathStyle::Stroke(StrokeOptions {
                                line_width: 5.,
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                ..StrokeOptions::default()
                            }));
                            let mut x = SLIDER_PADDING;
                            let end = width - SLIDER_PADDING;
                            while x <= end {
                                let y = mid
                                    - amplitude
                                        * ((x - SLIDER_PADDING) / WAVE_PERIOD * 2. * std::f32::consts::PI + phase)
                                            .sin();
                                let at = origin + point(px(x), px(y));
                                if x == SLIDER_PADDING {
                                    path.move_to(at)
                                } else {
                                    path.line_to(at)
                                }
                                x += 2.;
                            }
                            path.build().ok()
                        };
                        if let Some(path) = wave() {
                            window.paint_path(path, white(0.15));
                        }
                        if !enabled {
                            return;
                        }
                        let handle_x = SLIDER_PADDING + SLIDER_TRAVEL * value;
                        let clip = Bounds::new(origin, size(px(handle_x), px(height)));
                        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                            if let Some(path) = wave() {
                                window.paint_path(path, white(0.45));
                            }
                        });
                        // The handle grows with the value: 27 by 59 at full intensity.
                        let handle_width = 11. + 16. * value;
                        let handle_height = 43. + 16. * value;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    origin + point(px(handle_x - handle_width / 2.), px(mid - handle_height / 2.)),
                                    size(px(handle_width), px(handle_height)),
                                ),
                                white(1.),
                            )
                            .corner_radii(px(handle_width / 2.)),
                        );
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    fn render_dial(&self) -> impl IntoElement {
        let enabled = !self.theme.colors.is_empty();
        let tick = core_theme::noise_tick(self.theme.noise) as usize;
        let noise = tick as f32 / DIAL_DOTS as f32;
        let tile = (enabled && noise > 0.).then(|| {
            let mut shown = self.theme.clone();
            shown.noise = 1.;
            space_theme::texture(&shown).map(|(image, _)| image)
        });
        let ring = white(if self.dial_center_hovered { 0.3 } else { 0.15 });
        div()
            .id("browser.space-theme.texture")
            .role(Role::Button)
            .accessibility_id("browser.space-theme.texture")
            .aria_label(crate::ui::settings::strings::t("browser.space.theme.cycle_texture"))
            .aria_value(format!("{:.0}%", noise * 100.))
            .when(!enabled, |dial| dial.aria_disabled(true))
            .absolute()
            .left(px(DIAL[0]))
            .top(px(DIAL[1]))
            .size(px(DIAL[2]))
            .opacity(if enabled { 1. } else { 0.6 })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window, _| {
                        let center = bounds.origin + point(px(DIAL[2] / 2.), px(DIAL[3] / 2.));
                        for index in 0..DIAL_DOTS {
                            let turn = index as f32 / DIAL_DOTS as f32;
                            let angle = (turn * 360. - 90.).to_radians();
                            let passed = enabled && index < tick;
                            let radius = px(if passed { 3.5 } else { 2.5 });
                            let dot = center + point(px(DIAL_RADIUS * angle.cos()), px(DIAL_RADIUS * angle.sin()));
                            window.paint_quad(
                                fill(
                                    Bounds::new(dot - point(radius, radius), size(radius * 2., radius * 2.)),
                                    white(if passed { 0.6 } else { 0.15 }),
                                )
                                .corner_radii(radius),
                            );
                        }
                        let knob = Bounds::new(center - point(px(20.), px(20.)), size(px(40.), px(40.)));
                        if let Some(Some(tile)) = &tile {
                            window.paint_quad(fill(knob, white(0.6)).corner_radii(px(20.)));
                            let side = px(space_theme::TEXTURE_TILE);
                            let sample = Bounds::new(center - point(side / 2., side / 2.), size(side, side));
                            window.paint_image(knob, sample, gpui::Corners::all(px(20.)), tile.clone(), 0, false).ok();
                        }
                        window.paint_quad(
                            gpui::outline(
                                Bounds::new(knob.origin - point(px(0.5), px(0.5)), size(px(41.), px(41.))),
                                ring,
                                gpui::BorderStyle::Solid,
                            )
                            .corner_radii(px(20.5)),
                        );
                        if !enabled {
                            return;
                        }
                        // The indicator, a capsule along the ring turned with it.
                        let angle = (noise * 360. - 90.).to_radians();
                        let at = (
                            f32::from(center.x) + DIAL_RADIUS * angle.cos(),
                            f32::from(center.y) + DIAL_RADIUS * angle.sin(),
                        );
                        let turn = noise * 2. * std::f32::consts::PI;
                        let mut capsule = PathBuilder::fill();
                        let mut outline = Vec::new();
                        for (center_y, from) in [(-4., 180.), (4., 0.)] {
                            for step in 0..=12 {
                                let a = (from + step as f32 * 15.).to_radians();
                                outline.push((4. * a.cos(), center_y + 4. * a.sin()));
                            }
                        }
                        for (index, (x, y)) in outline.into_iter().enumerate() {
                            let rx = x * turn.cos() - y * turn.sin() + at.0;
                            let ry = x * turn.sin() + y * turn.cos() + at.1;
                            let p = point(px(rx), px(ry));
                            if index == 0 { capsule.move_to(p) } else { capsule.line_to(p) }
                        }
                        capsule.close();
                        if let Ok(path) = capsule.build() {
                            window.paint_path(path, white(1.));
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.knob_motion.is_running() || self.page_offset.is_running() || self.wave.1.is_some() {
            window.request_animation_frame();
        }
        let card =
            self.theme.colors.first().map_or(Rgba { r: 0.13, g: 0.13, b: 0.13, a: 1. }, |key| {
                rgba(&core_theme::palette(key.clone()).card, 1.)
            });
        let has_colors = !self.theme.colors.is_empty();
        let can_add = self.can_add();
        let modes = [
            (
                "browser.space-theme.mode.automatic",
                ts("browser.space.theme.mode_automatic"),
                "sparkles",
                CoreThemeMode::Automatic,
            ),
            (
                "browser.space-theme.mode.light",
                ts("browser.space.theme.mode_light"),
                "sun.max.fill",
                CoreThemeMode::Light,
            ),
            (
                "browser.space-theme.mode.dark",
                ts("browser.space.theme.mode_dark"),
                "moon.stars.fill",
                CoreThemeMode::Dark,
            ),
        ];
        let mut root = div()
            .id("browser.space-theme")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::dismiss))
            .role(Role::Group)
            .accessibility_id("browser.space-theme")
            .aria_label(crate::ui::settings::strings::t("browser.space.edit_theme_action"))
            .relative()
            .w(WIDTH)
            .h(HEIGHT)
            // NSPopover's corners on macOS 26, measured: a continuous curve about as wide as an 18.5 pt circle's.
            .rounded(crate::platform::popup_card_corner(px(18.5)))
            .overflow_hidden()
            .bg(card)
            .font_family(theme::ui_font_family())
            .child(self.render_pad());
        for (index, (id, label, symbol_name, mode)) in modes.into_iter().enumerate() {
            root = root.child(
                self.glyph_button(
                    id,
                    label,
                    symbol_name,
                    15.,
                    (MODE_XS[index], MODE_Y),
                    self.theme.mode == mode,
                    true,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose_mode(mode, cx))),
            );
        }
        root = root
            .child(
                self.glyph_button(
                    "browser.space-theme.remove-color",
                    ts("browser.space.theme.remove_color"),
                    "minus",
                    13.,
                    (EDIT_XS[0], EDIT_Y),
                    false,
                    has_colors,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.add_or_remove(false, cx))),
            )
            .child(
                self.glyph_button(
                    "browser.space-theme.add-color",
                    ts("browser.space.theme.add_color"),
                    "plus",
                    13.,
                    (EDIT_XS[1], EDIT_Y),
                    false,
                    can_add,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.add_or_remove(true, cx))),
            )
            .child(self.render_presets(cx))
            .child(
                self.glyph_button(
                    "browser.space-theme.previous-page",
                    ts("browser.space.theme.previous_page"),
                    "chevron.left",
                    14.,
                    (ARROW_XS[0], PRESET_Y),
                    false,
                    self.page > 0,
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.show_page(this.page as isize - 1, cx))),
            )
            .child(
                self.glyph_button(
                    "browser.space-theme.next-page",
                    ts("browser.space.theme.next_page"),
                    "chevron.right",
                    14.,
                    (ARROW_XS[1], PRESET_Y),
                    false,
                    self.page + 1 < self.presets.len(),
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.show_page(this.page as isize + 1, cx))),
            )
            .child(self.render_slider())
            .child(self.render_dial());
        // Drags on the pad, the slider and the dial go on while the pointer leaves them, so the window's own
        // pointer events drive them.
        let editor = cx.entity().downgrade();
        root.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let position =
                        move |at: Point<Pixels>| (f32::from(at.x - bounds.origin.x), f32::from(at.y - bounds.origin.y));
                    let scroll = editor.clone();
                    window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, _, cx| {
                        if phase.bubble() && inside(position(event.position), DIAL) {
                            scroll.update(cx, |this, cx| this.scroll_dial(event, cx)).ok();
                        }
                    });
                    let down = editor.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        if phase.bubble() && event.button == MouseButton::Left && bounds.contains(&event.position) {
                            down.update(cx, |this, cx| this.mouse_down(position(event.position), cx)).ok();
                        }
                    });
                    let moved = editor.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase.bubble() {
                            moved.update(cx, |this, cx| this.mouse_move(position(event.position), cx)).ok();
                        }
                    });
                    let up = editor.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() && event.button == MouseButton::Left {
                            up.update(cx, |this, cx| this.mouse_up(position(event.position), cx)).ok();
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_sit_where_the_pad_puts_their_colors() {
        let theme = core_theme::moving_key(empty_theme(), 60., -40.);
        let (x, y) = knob_positions(&theme)[0];
        assert!((x - (PAD_SIZE / 2. + 60.)).abs() < 0.5, "x {x}");
        assert!((y - (PAD_SIZE / 2. - 40.)).abs() < 0.5, "y {y}");
    }

    #[test]
    fn the_slider_and_the_dial_read_the_pointer_as_the_mac_does() {
        assert_eq!(ThemeEditor::slider_value(SLIDER[0] + SLIDER_PADDING), 0.);
        assert_eq!(ThemeEditor::slider_value(SLIDER[0] + SLIDER_PADDING + SLIDER_TRAVEL / 2.), 0.5);
        assert_eq!(ThemeEditor::slider_value(SLIDER[0] + SLIDER[2] + 20.), 1.);
        let (center_x, center_y) = ThemeEditor::dial_center();
        // A quarter turn snaps to the closest dot.
        assert!((dial_noise(0.5, (center_x + 30., center_y)) - 5. / 20.).abs() < 1e-6);
        // The top dot is always zero, from either direction.
        assert_eq!(dial_noise(0.9, (center_x + 1., center_y - 30.)), 0.);
        assert_eq!(dial_noise(0.1, (center_x - 1., center_y - 30.)), 0.);
    }

    #[test]
    fn a_press_finds_the_key_knob_before_the_others() {
        let theme = core_theme::adding_color(core_theme::moving_key(empty_theme(), 80., 0.));
        let positions = knob_positions(&theme);
        assert_eq!(knob_at(&theme, positions[0]), Some(0));
        assert_eq!(knob_at(&theme, positions[1]), Some(1));
        assert_eq!(knob_at(&theme, (5., 5.)), None);
    }

    #[test]
    fn joins_names_as_a_list() {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        assert_eq!(joined(&names(&["Red"])), "Red");
        assert_eq!(joined(&names(&["Red", "Blue"])), "Red and Blue");
        assert_eq!(joined(&names(&["Red", "Blue", "Green"])), "Red, Blue, and Green");
    }
}

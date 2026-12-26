//! The Boost editor, as the AppKit interface's `BrowserBoostEditorViewController`: a panel 184 pt wide whose middle
//! sits on the window's trailing edge halfway down, with the Boost's name and its menu, Undo, a color wheel (a tint's
//! light and dark colors), lightness turned around, the contrast, brightness and saturation sliders, a grid of fonts,
//! the text's size and case, Zap with the zapped elements, and Code, which opens the CSS and JavaScript beside it
//! ([`BoostCode`]). Every change applies to the site's open pages at once; the window keeps the Boosts and the
//! pages (`ui/window/boosts.rs`), and the Boost's rules are the Rust core's.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, Rgba, Role, SharedString,
    Subscription, Task, TextRun, Window, canvas, div, img, point, prelude::*, px, svg,
};
use openarc_core::{
    boosts::{self as core, CoreBoost},
    sync::model::{CoreBoostColors, CoreBoostTextCase, CoreBoostTint},
};
use resvg::tiny_skia::{
    Color, FillRule, GradientStop, Mask, Paint, PathBuilder, Pixmap, RadialGradient, Rect, SpreadMode, Transform,
};

use crate::ui::settings::ts;
use crate::{
    boosts::{self, BoostStore, BoostTarget},
    ui::{
        code_editor::{CodeEditor, CodeEditorEvent},
        settings::strings::t,
        symbols::{Weight, symbol},
        theme,
    },
};

gpui::actions!(boost_editor, [DismissBoostEditor]);

const KEY_CONTEXT: &str = "BoostEditor";

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("escape", DismissBoostEditor, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", DismissBoostEditor, Some("BoostCode")),
    ]
}

pub const WIDTH: f32 = 184.;
const INSET: f32 = 18.;
const CONTENT: f32 = WIDTH - INSET * 2.;
const HEADER: f32 = 40.;
const GAP: f32 = 16.;
const ROW: f32 = 36.;
const TOOL_GAP: f32 = 10.;
const PAIR_GAP: f32 = 8.;
pub const PANEL_RADIUS: f32 = 12.;
const BUTTON_RADIUS: f32 = 8.;
const WHEEL_RADIUS: f32 = 16.;
const WHEEL_RING: f32 = 6.;
const PRIMARY_PUCK: f32 = 28.;
const SECONDARY_PUCK: f32 = 20.;
const FONT_GRID_HEIGHT: f32 = 121.;
const FONT_GRID_RADIUS: f32 = 10.;
const FONT_COLUMNS: usize = 5;
const SLIDER_ROW: f32 = 36.;
/// The slider's knob: a capsule this wide and tall.
const SLIDER_KNOB: (f32, f32) = (18., 14.);
const ZAPPED_ROW: f32 = 22.;
const ZAPPED_VISIBLE: usize = 5;
/// The panels stay this far inside the screen's visible part.
pub const SCREEN_INSET: f32 = 8.;
pub const CODE_SIZE: (f32, f32) = (380., 440.);
/// The code panel's gap to the editor beside it.
pub const CODE_GAP: f32 = 8.;
/// Where the light puck rests before a tint is picked.
const RESTING_TINT: (f64, f64) = (20., 0.55);
const SECONDARY_HUE_OFFSET: f64 = 30.;
const CONTRAST_RANGE: (f64, f64) = (0.5, 1.5);
const BRIGHTNESS_RANGE: (f64, f64) = (0.5, 1.5);
/// CSS applies this long after typing stops.
const CSS_COMMIT_DELAY: Duration = Duration::from_millis(300);

fn zap_hint() -> &'static str {
    ts("browser.boost_editor.zap_hint")
}

/// The editor's colors, light and dark as the AppKit editor's dynamic ones.
#[derive(Clone, Copy)]
pub struct Palette {
    pub panel: Rgba,
    button: Rgba,
    button_hover: Rgba,
    card: Rgba,
    pub border: Rgba,
    active: Rgba,
    label: Rgba,
    secondary: Rgba,
    tertiary: Rgba,
    dot: Rgba,
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba { r, g, b, a }
}

impl Palette {
    pub fn for_window(window: &Window) -> Self {
        Self::new(matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark))
    }

    fn new(dark: bool) -> Self {
        if dark {
            Self {
                panel: rgba(0.157, 0.153, 0.169, 1.),
                button: rgba(1., 1., 1., 0.09),
                button_hover: rgba(1., 1., 1., 0.14),
                card: rgba(1., 1., 1., 0.06),
                border: rgba(1., 1., 1., 0.1),
                active: rgba(0.259, 0.325, 0.843, 1.),
                label: rgba(0.92, 0.92, 0.92, 1.),
                secondary: rgba(1., 1., 1., 0.5),
                tertiary: rgba(1., 1., 1., 0.4),
                dot: rgba(1., 1., 1., 0.08),
            }
        } else {
            Self {
                panel: rgba(0.992, 0.988, 1., 1.),
                button: rgba(0.922, 0.918, 0.929, 1.),
                button_hover: rgba(0.882, 0.878, 0.894, 1.),
                card: rgba(1., 1., 1., 1.),
                border: rgba(0., 0., 0., 0.08),
                active: rgba(0.259, 0.325, 0.843, 1.),
                label: rgba(0.2, 0.2, 0.22, 1.),
                secondary: rgba(0., 0., 0., 0.42),
                tertiary: rgba(0., 0., 0., 0.32),
                dot: rgba(0., 0., 0., 0.07),
            }
        }
    }
}

/// The line an AppKit label of this size takes.
fn line(size: f32) -> Pixels {
    px(size * 1.193)
}

fn text_width(text: &str, size: f32, weight: FontWeight, window: &Window) -> f32 {
    let font = gpui::Font { weight, ..gpui::font(theme::ui_font_family()) };
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(SharedString::from(text.to_owned()), px(size), &[run], None).width)
}

/// How tall a wrapping label of `text` at `size` is in `width`.
fn wrapped_height(text: &str, size: f32, width: f32, window: &Window) -> f32 {
    let font = gpui::font(theme::ui_font_family());
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = window
        .text_system()
        .shape_text(SharedString::from(text.to_owned()), px(size), &[run], Some(px(width)), None)
        .map(|lines| lines.iter().map(|line| line.wrap_boundaries.len() + 1).sum::<usize>())
        .unwrap_or(1);
    (lines as f32 * (size * 1.193)).ceil()
}

/// The zap hint's height, as it wraps in the editor.
pub fn zap_hint_height(window: &Window) -> f32 {
    wrapped_height(zap_hint(), 11., CONTENT, window)
}

/// The editor's height: its controls top to bottom.
pub fn height(advanced: bool, zap_hint: Option<f32>, zapped: usize) -> f32 {
    let mut y = HEADER + GAP + CONTENT + GAP + ROW + GAP;
    if advanced {
        y += SLIDER_ROW * 3. + GAP - 4.;
    }
    y += FONT_GRID_HEIGHT + GAP + ROW + GAP + ROW;
    if let Some(hint) = zap_hint {
        y += 6. + hint;
    }
    if zapped > 0 {
        y += 6. + zapped.min(ZAPPED_VISIBLE) as f32 * ZAPPED_ROW;
    }
    y + GAP + ROW + INSET
}

fn percent(zoom: f64) -> String {
    format!("{}%", (zoom * 100.).round() as i64)
}

fn case_title(case: CoreBoostTextCase) -> &'static str {
    match case {
        CoreBoostTextCase::Capitalize => "Aa",
        CoreBoostTextCase::Uppercase => "AA",
        CoreBoostTextCase::Lowercase => "aa",
    }
}

fn case_menu_title(case: Option<CoreBoostTextCase>) -> &'static str {
    match case {
        None => ts("browser.boost_editor.case_original"),
        Some(CoreBoostTextCase::Capitalize) => ts("browser.boost_editor.case_capitalize"),
        Some(CoreBoostTextCase::Uppercase) => ts("browser.boost_editor.case_uppercase"),
        Some(CoreBoostTextCase::Lowercase) => ts("browser.boost_editor.case_lowercase"),
    }
}

fn default_colors() -> CoreBoostColors {
    CoreBoostColors { tint: None, inverts_lightness: false, contrast: 1., brightness: 1., original_saturation: 0. }
}

fn resting_tint() -> CoreBoostTint {
    CoreBoostTint { hue: RESTING_TINT.0, saturation: RESTING_TINT.1, secondary_hue_offset: SECONDARY_HUE_OFFSET }
}

fn secondary_hue(tint: &CoreBoostTint) -> f64 {
    core::boost_normalized_hue(tint.hue + tint.secondary_hue_offset)
}

fn color(rgb: Vec<f64>, alpha: f32) -> Rgba {
    rgba(rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, alpha)
}

/// How far a puck's middle may go from the wheel's center: the inner square's edge.
fn reach() -> f64 {
    f64::from(CONTENT / 2. - WHEEL_RING - PRIMARY_PUCK / 2.)
}

/// A puck's middle for a hue (degrees, clockwise from the right) and saturation, from the wheel's top left.
fn puck_center(hue: f64, saturation: f64) -> (f32, f32) {
    let angle = hue.to_radians();
    let distance = saturation * reach();
    let middle = f64::from(CONTENT / 2.);
    ((middle + angle.cos() * distance) as f32, (middle + angle.sin() * distance) as f32)
}

/// The tint a point of the wheel picks, keeping the dark color's offset.
fn tint_at(at: (f32, f32), offset: f64) -> CoreBoostTint {
    let middle = CONTENT / 2.;
    let (dx, dy) = (f64::from(at.0 - middle), f64::from(at.1 - middle));
    let hue = dy.atan2(dx).to_degrees();
    let saturation = ((dx * dx + dy * dy).sqrt() / reach().max(1.)).min(1.);
    core::boost_tint(hue, saturation, offset)
}

/// The wheel's frame and inside as the AppKit editor draws them: a rounded square framed by every hue once a tint
/// is picked (gray before), the card's color inside with the light color's glow around its puck and a faint dot
/// grid. `scale` pixels a point.
fn wheel_image(tint: Option<&CoreBoostTint>, palette: &Palette, scale: f32) -> Option<Arc<RenderImage>> {
    let pixels = (CONTENT * scale).round() as u32;
    let mut pixmap = Pixmap::new(pixels, pixels)?;
    let base = Transform::from_scale(scale, scale);
    let paint = |color: Rgba| {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba(color.r, color.g, color.b, color.a).unwrap_or(Color::BLACK));
        paint.anti_alias = true;
        paint
    };
    let rounded = |rect: Rect, radius: f32| {
        let mut path = PathBuilder::new();
        let (x, y, w, h, r) = (rect.x(), rect.y(), rect.width(), rect.height(), radius);
        // Circular arcs as cubic curves.
        let k = 0.552_284_8 * r;
        path.move_to(x + r, y);
        path.line_to(x + w - r, y);
        path.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        path.line_to(x + w, y + h - r);
        path.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        path.line_to(x + r, y + h);
        path.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        path.line_to(x, y + r);
        path.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        path.close();
        path.finish()
    };
    let outer = Rect::from_xywh(0., 0., CONTENT, CONTENT)?;
    let inner = Rect::from_xywh(WHEEL_RING, WHEEL_RING, CONTENT - 2. * WHEEL_RING, CONTENT - 2. * WHEEL_RING)?;
    let outer_path = rounded(outer, WHEEL_RADIUS)?;
    let inner_path = rounded(inner, WHEEL_RADIUS - WHEEL_RING)?;
    // The ring.
    let mut ring = Mask::new(pixels, pixels)?;
    ring.fill_path(&outer_path, FillRule::Winding, true, base);
    let mut hole = Mask::new(pixels, pixels)?;
    hole.fill_path(&inner_path, FillRule::Winding, true, base);
    for (ring, hole) in ring.data_mut().iter_mut().zip(hole.data()) {
        *ring = ((u16::from(*ring) * u16::from(255 - *hole)) / 255) as u8;
    }
    let middle = CONTENT / 2.;
    if tint.is_some() {
        // Thin wedges from the middle, one hue each, clockwise from the right.
        let radius = (CONTENT * CONTENT * 2.).sqrt();
        let step = 3.;
        let mut hue = 0.;
        while hue < 360. {
            let mut wedge = PathBuilder::new();
            wedge.move_to(middle, middle);
            let (start, end) = ((hue as f32).to_radians(), ((hue + step + 0.5) as f32).to_radians());
            let segments = 3;
            for index in 0..=segments {
                let angle = start + (end - start) * index as f32 / segments as f32;
                wedge.line_to(middle + angle.cos() * radius, middle + angle.sin() * radius);
            }
            wedge.close();
            if let Some(wedge) = wedge.finish() {
                let fill = color(core::boost_rgb(hue + step / 2., 0.95, 0.55), 1.);
                pixmap.fill_path(&wedge, &paint(fill), FillRule::Winding, base, Some(&ring));
            }
            hue += step;
        }
    } else {
        pixmap.fill_path(&outer_path, &paint(palette.button), FillRule::Winding, base, Some(&ring));
    }
    // The inside.
    pixmap.fill_path(&inner_path, &paint(palette.card), FillRule::Winding, base, None);
    let mut inside = Mask::new(pixels, pixels)?;
    inside.fill_path(&inner_path, FillRule::Winding, true, base);
    if let Some(tint) = tint {
        let glow = color(core::boost_rgb(tint.hue, tint.saturation, 0.9), 0.7);
        let (x, y) = puck_center(tint.hue, tint.saturation);
        let stops = vec![
            GradientStop::new(0., Color::from_rgba(glow.r, glow.g, glow.b, 0.7).unwrap_or(Color::WHITE)),
            GradientStop::new(1., Color::from_rgba(glow.r, glow.g, glow.b, 0.).unwrap_or(Color::TRANSPARENT)),
        ];
        let reach = (CONTENT - 2. * WHEEL_RING) * 0.8;
        if let Some(shader) = RadialGradient::new(
            resvg::tiny_skia::Point::from_xy(x, y),
            0.,
            resvg::tiny_skia::Point::from_xy(x, y),
            reach,
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint { shader, anti_alias: true, ..Paint::default() };
            pixmap.fill_rect(inner, &paint, base, Some(&inside));
        }
    }
    let dot = paint(palette.dot);
    let mut y = WHEEL_RING + 4.;
    while y < CONTENT - WHEEL_RING {
        let mut x = WHEEL_RING + 4.;
        while x < CONTENT - WHEEL_RING {
            if let Some(circle) = Rect::from_xywh(x - 0.75, y - 0.75, 1.5, 1.5).and_then(PathBuilder::from_oval) {
                pixmap.fill_path(&circle, &dot, FillRule::Winding, base, Some(&inside));
            }
            x += 7.;
        }
        y += 7.;
    }
    // GPUI takes BGRA with straight alpha.
    let mut bytes = Vec::with_capacity(pixmap.pixels().len() * 4);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        bytes.extend_from_slice(&[color.blue(), color.green(), color.red(), color.alpha()]);
    }
    let buffer = image::RgbaImage::from_raw(pixels, pixels, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoostEditorEvent {
    /// The editor's Boost as it is now.
    Set(CoreBoost),
    Undo(Option<CoreBoost>, Option<CoreBoost>),
    Close,
    /// Escape: zapping ends first, then the editor closes.
    Escape,
    ToggleCode,
    ToggleZap,
    StopZap,
    Rename,
    Delete,
    /// Share Boost…: the window publishes its link.
    Share,
    /// The controls changed their height.
    Layout,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Primary,
    Secondary,
    Slider(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum ButtonStyle {
    /// A gray key, filled with the accent while on.
    Filled,
    /// A small gray circle.
    Round,
    /// No fill until hovered.
    Plain,
}

/// A button of the editor: where it sits and what it shows.
struct Button<'a> {
    id: &'a str,
    label: &'a str,
    frame: (f32, f32, f32, f32),
    style: ButtonStyle,
    title: &'a str,
    symbol: Option<&'a str>,
    active: bool,
    enabled: bool,
    leading: bool,
}

pub struct BoostEditor {
    target: BoostTarget,
    store: Rc<RefCell<BoostStore>>,
    focus_handle: FocusHandle,
    /// Changes this editor can take back, newest last.
    undo: Vec<(Option<CoreBoost>, Option<CoreBoost>)>,
    advanced: bool,
    /// Set by the window: the code panel shows, the site's page zaps, and the page shown is the Boost's own.
    pub code_open: bool,
    pub zapping: bool,
    pub can_zap: bool,
    /// The window can publish the Boost's link: the title menu offers Share Boost….
    pub can_share: bool,
    /// A drag of the wheel or a slider records one undo step at its start.
    continuous: bool,
    drag: Option<Drag>,
    /// The tint the wheel shows while it is dragged.
    dragged_tint: Option<CoreBoostTint>,
    hovered: Option<SharedString>,
    wheel: Option<((Option<(i64, i64)>, bool, u32), Arc<RenderImage>)>,
    /// The height the panel was last given.
    pub shown_height: f32,
}

impl EventEmitter<BoostEditorEvent> for BoostEditor {}

impl Focusable for BoostEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BoostEditor {
    pub fn new(target: BoostTarget, store: Rc<RefCell<BoostStore>>, height: f32, cx: &mut Context<Self>) -> Self {
        Self {
            target,
            store,
            focus_handle: cx.focus_handle(),
            undo: Vec::new(),
            advanced: false,
            code_open: false,
            zapping: false,
            can_zap: true,
            can_share: false,
            continuous: false,
            drag: None,
            dragged_tint: None,
            hovered: None,
            wheel: None,
            shown_height: height,
        }
    }

    pub fn target(&self) -> &BoostTarget {
        &self.target
    }

    fn boost(&self) -> CoreBoost {
        self.store.borrow().boost_or_new(&self.target)
    }

    /// The height the controls need now.
    pub fn wanted_height(&self, window: &Window) -> f32 {
        let zapped = self.store.borrow().boost(&self.target.id).map_or(0, |boost| boost.zapped_selectors.len());
        height(self.advanced, self.zapping.then(|| zap_hint_height(window)), zapped)
    }

    /// One change of the Boost, which keeps it on, as an undo step of its own unless a drag already recorded one.
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut CoreBoost)) {
        if !self.continuous {
            self.record_undo();
        }
        let mut boost = self.boost();
        edit(&mut boost);
        boost.is_enabled = !boost.holds_script();
        if let Some((_, edited)) = self.undo.last_mut() {
            *edited = (!boost.is_empty()).then(|| boost.clone());
        }
        cx.emit(BoostEditorEvent::Set(boost));
        cx.notify();
    }

    fn change_colors(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut CoreBoostColors)) {
        self.change(cx, |boost| {
            let mut colors = boost.colors.clone().unwrap_or_else(default_colors);
            edit(&mut colors);
            boost.colors = Some(colors);
        });
    }

    fn record_undo(&mut self) {
        let previous = self.store.borrow().boost(&self.target.id).cloned();
        self.undo.push((previous.clone(), previous));
    }

    /// Takes back the last change.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let Some((previous, edited)) = self.undo.pop() else { return };
        cx.emit(BoostEditorEvent::Undo(previous, edited));
        cx.notify();
    }

    /// Renaming records an undo step, as the AppKit editor's does.
    pub fn will_rename(&mut self) {
        self.record_undo();
    }

    pub fn did_rename(&mut self) {
        if let Some((_, edited)) = self.undo.last_mut() {
            *edited = self.store.borrow().boost(&self.target.id).cloned();
        }
    }

    fn begin_continuous(&mut self) {
        self.record_undo();
        self.continuous = true;
    }

    fn end_continuous(&mut self, cx: &mut Context<Self>) {
        self.continuous = false;
        self.drag = None;
        self.dragged_tint = None;
        cx.notify();
    }

    fn wheel_origin() -> (f32, f32) {
        (INSET, HEADER + GAP)
    }

    fn slider_top(index: usize) -> f32 {
        HEADER + GAP + CONTENT + GAP + ROW + GAP + index as f32 * SLIDER_ROW
    }

    fn slider_value(x: f32, index: usize) -> f64 {
        let (low, high) = Self::slider_range(index);
        let knob = SLIDER_KNOB.0;
        let fraction = ((x - INSET - knob / 2.) / (CONTENT - knob)).clamp(0., 1.);
        low + (high - low) * f64::from(fraction)
    }

    fn slider_range(index: usize) -> (f64, f64) {
        match index {
            0 => CONTRAST_RANGE,
            1 => BRIGHTNESS_RANGE,
            _ => (0., 1.),
        }
    }

    fn mouse_down(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let (left, top) = Self::wheel_origin();
        let local = (at.0 - left, at.1 - top);
        if (0. ..=CONTENT).contains(&local.0) && (0. ..=CONTENT).contains(&local.1) {
            let colors = self.boost().colors;
            let tint = colors.as_ref().and_then(|colors| colors.tint.clone());
            let current = tint.clone().unwrap_or_else(resting_tint);
            let secondary = puck_center(secondary_hue(&current), current.saturation);
            let primary = puck_center(current.hue, current.saturation);
            let distance = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            let on_secondary = tint.is_some()
                && distance(local, secondary) <= SECONDARY_PUCK / 2. + 3.
                && distance(local, primary) > PRIMARY_PUCK / 2.;
            self.drag = Some(if on_secondary { Drag::Secondary } else { Drag::Primary });
            self.begin_continuous();
            self.drag_to(at, cx);
            return;
        }
        if self.advanced {
            for index in 0..3 {
                let top = Self::slider_top(index) + 15.;
                let enabled = index < 2 || self.boost().colors.as_ref().is_some_and(|colors| colors.tint.is_some());
                if enabled && (INSET..=INSET + CONTENT).contains(&at.0) && (top..=top + 18.).contains(&at.1) {
                    self.drag = Some(Drag::Slider(index));
                    self.begin_continuous();
                    self.drag_to(at, cx);
                    return;
                }
            }
        }
    }

    fn drag_to(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        match drag {
            Drag::Primary | Drag::Secondary => {
                let (left, top) = Self::wheel_origin();
                let local = (at.0 - left, at.1 - top);
                let current = self
                    .dragged_tint
                    .clone()
                    .or_else(|| self.boost().colors.and_then(|colors| colors.tint))
                    .unwrap_or_else(resting_tint);
                let next = if drag == Drag::Secondary {
                    let middle = CONTENT / 2.;
                    let angle = f64::from(local.1 - middle).atan2(f64::from(local.0 - middle)).to_degrees();
                    let mut offset = core::boost_normalized_hue(angle - current.hue);
                    if offset > 180. {
                        offset -= 360.;
                    }
                    core::boost_tint(current.hue, current.saturation, offset)
                } else {
                    tint_at(local, current.secondary_hue_offset)
                };
                self.dragged_tint = Some(next.clone());
                self.change_colors(cx, |colors| colors.tint = Some(next));
            }
            Drag::Slider(index) => {
                let value = Self::slider_value(at.0, index);
                self.change_colors(cx, |colors| match index {
                    0 => colors.contrast = value,
                    1 => colors.brightness = value,
                    _ => colors.original_saturation = value,
                });
            }
        }
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.end_continuous(cx);
        }
    }

    fn set_hovered(&mut self, id: SharedString, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered = Some(id);
        } else if self.hovered.as_ref() == Some(&id) {
            self.hovered = None;
        }
        cx.notify();
    }

    fn show_menu(
        &mut self,
        at: Point<Pixels>,
        items: Vec<openarc_native::MenuItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, usize, &mut Context<Self>) + 'static,
    ) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Some(index) = anchor.show(cx, at, &items).await else { return };
            this.update(cx, |this, cx| chosen(this, index, cx)).ok();
        })
        .detach();
    }

    fn show_title_menu(&mut self, below: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let has_content = self.store.borrow().boost(&self.target.id).is_some_and(boosts::has_content);
        let mut items = vec![
            MenuItem::new(ts("browser.boost_editor.rename"), true),
            MenuItem::new(ts("browser.boost_editor.reset_all"), has_content),
            MenuItem::new(t("browser.boost.shuffle"), true),
            MenuItem::separator(),
        ];
        // Delete stays the last item, so its index follows whether Share Boost… is there.
        let delete = if self.can_share {
            items.push(MenuItem::new(t("browser.share.boost"), has_content));
            items.push(MenuItem::separator());
            6
        } else {
            4
        };
        items.push(MenuItem::new(ts("browser.boost_editor.delete_menu"), true));
        self.show_menu(point(px(below.0), px(below.1)), items, window, cx, move |this, index, cx| match index {
            2 => this.shuffle(cx),
            4 if delete == 6 => cx.emit(BoostEditorEvent::Share),
            index if index == delete => cx.emit(BoostEditorEvent::Delete),
            0 => cx.emit(BoostEditorEvent::Rename),
            1 => {
                if this.zapping {
                    cx.emit(BoostEditorEvent::StopZap);
                }
                this.change(cx, |boost| {
                    let title = boost.title.clone();
                    let sync_id = boost.sync_id.clone();
                    *boost = boosts::new_boost(&boost.host);
                    boost.sync_id = sync_id;
                    boost.title = title;
                });
            }
            _ => {}
        });
    }

    /// Shuffle: a random tint and another font, as one undo step (`BrowserChromeModel.shuffleBoost`).
    pub fn shuffle(&mut self, cx: &mut Context<Self>) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos() as u64);
        self.change(cx, |boost| *boost = openarc_core::boosts::boost_shuffled(boost.clone(), seed));
    }

    fn show_size_menu(&mut self, below: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let current = boosts::zoom(&self.boost());
        let items = boosts::TEXT_ZOOM_LEVELS
            .iter()
            .map(|level| openarc_native::MenuItem {
                checked: *level == current,
                ..openarc_native::MenuItem::new(percent(*level), true)
            })
            .collect();
        self.show_menu(point(px(below.0), px(below.1)), items, window, cx, |this, index, cx| {
            let level = boosts::TEXT_ZOOM_LEVELS[index];
            this.change(cx, |boost| boost.text_zoom = (level != 1.).then_some(level));
        });
    }

    fn show_case_menu(&mut self, below: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let current = self.boost().text_case;
        let cases = [
            None,
            Some(CoreBoostTextCase::Capitalize),
            Some(CoreBoostTextCase::Uppercase),
            Some(CoreBoostTextCase::Lowercase),
        ];
        let items = cases
            .iter()
            .map(|case| openarc_native::MenuItem {
                checked: *case == current,
                ..openarc_native::MenuItem::new(case_menu_title(*case), true)
            })
            .collect();
        self.show_menu(point(px(below.0), px(below.1)), items, window, cx, move |this, index, cx| {
            this.change(cx, |boost| boost.text_case = cases[index]);
        });
    }

    fn wheel_picture(
        &mut self,
        tint: Option<&CoreBoostTint>,
        palette: &Palette,
        dark: bool,
        window: &Window,
    ) -> Option<Arc<RenderImage>> {
        let scale = window.scale_factor();
        let key = (
            tint.map(|tint| ((tint.hue * 100.).round() as i64, (tint.saturation * 1000.).round() as i64)),
            dark,
            (scale * 100.) as u32,
        );
        if let Some((cached, image)) = &self.wheel
            && *cached == key
        {
            return Some(image.clone());
        }
        let image = wheel_image(tint, palette, scale)?;
        self.wheel = Some((key, image.clone()));
        Some(image)
    }

    fn render_button(
        &self,
        button: Button<'_>,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (x, y, width, height) = button.frame;
        let id = SharedString::from(format!("browser.boost-editor.{}", button.id));
        let hovered = self.hovered.as_ref() == Some(&id);
        let fill = match button.style {
            ButtonStyle::Filled if button.active => palette.active,
            ButtonStyle::Filled | ButtonStyle::Round if hovered && button.enabled => palette.button_hover,
            ButtonStyle::Filled | ButtonStyle::Round => palette.button,
            ButtonStyle::Plain if hovered && button.enabled => palette.button,
            ButtonStyle::Plain => rgba(0., 0., 0., 0.),
        };
        let content = if button.active { rgba(1., 1., 1., 1.) } else { palette.label };
        let symbol_color = if button.active {
            content
        } else if button.title.is_empty() || button.style == ButtonStyle::Round {
            palette.secondary
        } else {
            content
        };
        let glyph = button.symbol.map(|name| {
            let (size, weight) = match button.style {
                ButtonStyle::Round => (7., Weight::Bold),
                // The name's chevron takes the size of a button without a title, as AppKit sizes it before the
                // name arrives.
                ButtonStyle::Plain => (13., Weight::Medium),
                ButtonStyle::Filled => (14., Weight::Medium),
            };
            symbol(name, size, weight)
        });
        let hover_id = id.clone();
        let mut element = div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(button.label.to_owned())
            .when(button.active, |element| element.aria_toggled(gpui::Toggled::True))
            .when(!button.enabled, |element| element.aria_disabled(true))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .rounded(px(if button.style == ButtonStyle::Round { 8. } else { BUTTON_RADIUS }))
            .bg(fill)
            .opacity(if button.enabled { 1. } else { 0.45 })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered(hover_id.clone(), *hovered, cx)));
        let symbol_size =
            glyph.as_ref().map_or((0., 0.), |glyph| (f32::from(glyph.size.width), f32::from(glyph.size.height)));
        let title_height = 16.;
        let title_y = (height - title_height) / 2.;
        let title_width = if button.title.is_empty() {
            0.
        } else {
            text_width(button.title, 13., FontWeight::SEMIBOLD, window).ceil() + 4.
        };
        let (title_x, title_shown_width, symbol_x) = if button.title.is_empty() {
            (0., 0., (width - symbol_size.0) / 2.)
        } else if button.leading {
            (14., width - 40., width - 14. - symbol_size.0)
        } else {
            let gap = if glyph.is_some() { 4. } else { 0. };
            let total = (title_width + gap + symbol_size.0).min(width - 8.);
            let shown = total - gap - symbol_size.0;
            let x = (width - total) / 2.;
            (x, shown, x + shown + gap)
        };
        if !button.title.is_empty() {
            element = element.child(
                div()
                    .absolute()
                    .left(px(title_x + 2.))
                    .top(px(title_y))
                    .w(px((title_shown_width - 2.).max(0.)))
                    .h(px(title_height))
                    .text_size(px(13.))
                    .line_height(px(title_height))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(content)
                    .truncate()
                    .child(button.title.to_owned()),
            );
        }
        if let Some(glyph) = glyph {
            element = element.child(
                svg()
                    .path(glyph.path)
                    .absolute()
                    .left(px(symbol_x))
                    .top(px((height - symbol_size.1) / 2.))
                    .w(glyph.size.width)
                    .h(glyph.size.height)
                    .text_color(symbol_color),
            );
        }
        element
    }

    fn render_wheel(&mut self, boost: &CoreBoost, palette: &Palette, dark: bool, window: &Window) -> AnyElement {
        let colors = boost.colors.clone().unwrap_or_else(default_colors);
        let tint = self.dragged_tint.clone().or(colors.tint.clone());
        let image = self.wheel_picture(tint.as_ref(), palette, dark, window);
        let (left, top) = Self::wheel_origin();
        let shown = tint.clone().unwrap_or_else(resting_tint);
        let (dark_color, light_color) = match &tint {
            Some(tint) => (
                color(core::boost_rgb(secondary_hue(tint), tint.saturation, 0.18), 1.),
                color(core::boost_rgb(tint.hue, tint.saturation, 0.7), 1.),
            ),
            None => (rgba(0.45, 0.45, 0.45, 1.), rgba(0.78, 0.78, 0.78, 1.)),
        };
        let puck = |center: (f32, f32), diameter: f32, fill: Rgba| {
            div()
                .absolute()
                .left(px(center.0 - diameter / 2.))
                .top(px(center.1 - diameter / 2.))
                .size(px(diameter))
                .rounded_full()
                .bg(rgba(1., 1., 1., 1.))
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., 0.25),
                    // A flipped view's shadow offset points up.
                    offset: point(px(0.), px(-1.)),
                    blur_radius: px(3.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(div().absolute().left(px(2.)).top(px(2.)).size(px(diameter - 4.)).rounded_full().bg(fill))
        };
        let mut wheel = div()
            .id("browser.boost-editor.colors")
            .role(Role::Group)
            .accessibility_id("browser.boost-editor.colors")
            .aria_label(crate::ui::settings::strings::t("browser.boost_editor.colors"))
            .absolute()
            .left(px(left))
            .top(px(top))
            .size(px(CONTENT));
        if let Some(image) = image {
            wheel = wheel.child(img(image).absolute().left(px(0.)).top(px(0.)).size(px(CONTENT)));
        }
        wheel
            .child(puck(puck_center(secondary_hue(&shown), shown.saturation), SECONDARY_PUCK, dark_color))
            .child(puck(puck_center(shown.hue, shown.saturation), PRIMARY_PUCK, light_color))
            .into_any_element()
    }

    /// A small slider with its name above it, as AppKit's `NSSlider` draws one: a 4 pt track, lighter up to the
    /// knob, and an 18 by 14 pt capsule knob.
    fn render_slider(&self, index: usize, value: f64, enabled: bool, palette: &Palette, dark: bool) -> AnyElement {
        let (title, id) = match index {
            0 => (ts("browser.boost_editor.contrast"), "contrast"),
            1 => (ts("browser.boost_editor.brightness"), "brightness"),
            _ => (ts("browser.boost_editor.original_saturation"), "original-saturation"),
        };
        let (low, high) = Self::slider_range(index);
        let fraction = ((value - low) / (high - low)).clamp(0., 1.) as f32;
        let travel = CONTENT - SLIDER_KNOB.0;
        let knob_x = travel * fraction;
        let (filled, track, knob) = if dark {
            (rgba(1., 1., 1., 0.2), rgba(1., 1., 1., 0.08), rgba(0.871, 0.871, 0.875, 1.))
        } else {
            (rgba(0., 0., 0., 0.25), rgba(0., 0., 0., 0.08), rgba(1., 1., 1., 1.))
        };
        let id = SharedString::from(format!("browser.boost-editor.{id}"));
        div()
            .absolute()
            .left(px(INSET))
            .top(px(Self::slider_top(index)))
            .w(px(CONTENT))
            .h(px(SLIDER_ROW))
            .child(
                div()
                    .absolute()
                    .left(px(2.))
                    .top(px(0.))
                    .w(px(CONTENT))
                    .h(px(14.))
                    .text_size(px(11.))
                    .line_height(line(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.secondary)
                    .opacity(if enabled { 1. } else { 0.45 })
                    .child(title),
            )
            .child(
                div()
                    .id(id.clone())
                    .role(Role::Slider)
                    .accessibility_id(id)
                    .aria_label(title)
                    .aria_value(format!("{:.0}%", fraction * 100.))
                    .when(!enabled, |slider| slider.aria_disabled(true))
                    .absolute()
                    .left(px(0.))
                    .top(px(15.))
                    .w(px(CONTENT))
                    .h(px(18.))
                    .opacity(if enabled { 1. } else { 0.6 })
                    .child(div().absolute().left(px(0.)).top(px(7.)).w(px(CONTENT)).h(px(4.)).rounded(px(2.)).bg(track))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(7.))
                            .w(px(knob_x + SLIDER_KNOB.0 / 2.))
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(filled),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(knob_x))
                            .top(px(2.))
                            .w(px(SLIDER_KNOB.0))
                            .h(px(SLIDER_KNOB.1))
                            .rounded(px(SLIDER_KNOB.1 / 2.))
                            .bg(knob)
                            .shadow(vec![gpui::BoxShadow {
                                color: gpui::hsla(0., 0., 0., 0.2),
                                offset: point(px(0.), px(0.5)),
                                blur_radius: px(1.),
                                spread_radius: px(0.),
                                inset: false,
                            }]),
                    ),
            )
            .into_any_element()
    }

    fn render_fonts(&self, top: f32, selected: Option<&str>, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let fonts = core::boost_fonts();
        let rows = fonts.len().div_ceil(FONT_COLUMNS);
        let padding = 4.;
        let cell_width = (CONTENT - padding * 2.) / FONT_COLUMNS as f32;
        let cell_height = (FONT_GRID_HEIGHT - padding * 2.) / rows as f32;
        let mut grid = div()
            .id("browser.boost-editor.fonts")
            .role(Role::Group)
            .accessibility_id("browser.boost-editor.fonts")
            .aria_label(crate::ui::settings::strings::t("browser.boost_editor.fonts"))
            .absolute()
            .left(px(INSET))
            .top(px(top))
            .w(px(CONTENT))
            .h(px(FONT_GRID_HEIGHT))
            .rounded(px(FONT_GRID_RADIUS))
            .bg(palette.card)
            .border_1()
            .border_color(palette.border);
        for (index, font) in fonts.into_iter().enumerate() {
            let id = SharedString::from(format!("browser.boost-editor.font.{}", font.family));
            let hovered = self.hovered.as_ref() == Some(&id);
            let is_selected = selected == Some(font.family.as_str());
            let (fill, text) = if is_selected {
                (palette.active, rgba(1., 1., 1., 1.))
            } else if hovered {
                (palette.button, palette.label)
            } else {
                (rgba(0., 0., 0., 0.), palette.tertiary)
            };
            let x = padding + (index % FONT_COLUMNS) as f32 * cell_width + 1.;
            let y = padding + (index / FONT_COLUMNS) as f32 * cell_height + 1.;
            let family = font.family.clone();
            let hover_id = id.clone();
            grid =
                grid.child(
                    div()
                        .id(id.clone())
                        .role(Role::Button)
                        .accessibility_id(id)
                        .aria_label(font.family.clone())
                        .when(is_selected, |cell| cell.aria_toggled(gpui::Toggled::True))
                        // The grid's border takes a point; cells sit from its outer edge.
                        .absolute()
                        .left(px(x - 1.))
                        .top(px(y - 1.))
                        .w(px(cell_width - 2.))
                        .h(px(cell_height - 2.))
                        .rounded(px(6.))
                        .bg(fill)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .font_family(SharedString::from(font.family.clone()))
                        .text_color(text)
                        .child("Aa")
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            this.set_hovered(hover_id.clone(), *hovered, cx)
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let picked = (!is_selected).then(|| family.clone());
                            this.change(cx, |boost| boost.font_family = picked);
                        })),
                );
        }
        grid.into_any_element()
    }

    fn render_zapped(&self, top: f32, selectors: &[String], palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let visible = selectors.len().min(ZAPPED_VISIBLE) as f32;
        let mut list = div()
            .id("browser.boost-editor.zapped")
            .absolute()
            .left(px(INSET))
            .top(px(top))
            .w(px(CONTENT))
            .h(px(visible * ZAPPED_ROW))
            .overflow_y_scroll();
        let mut rows = div().flex().flex_col().w(px(CONTENT));
        for (index, selector) in selectors.iter().enumerate() {
            let removed = selector.clone();
            let id = SharedString::from(format!("browser.boost-editor.remove-hidden-element.{index}"));
            let hovered = self.hovered.as_ref() == Some(&id);
            let glyph = symbol("arrow.uturn.backward", 13., Weight::Medium);
            let hover_id = id.clone();
            rows = rows.child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(CONTENT))
                    .h(px(ZAPPED_ROW))
                    .child(
                        div()
                            .absolute()
                            .left(px(4.))
                            .top(px((ZAPPED_ROW - 14.) / 2.))
                            .w(px(CONTENT - 28.))
                            .h(px(14.))
                            .text_size(px(10.5))
                            .line_height(px(14.))
                            .font_family(super::easel_editor::MONO_FAMILY)
                            .text_color(palette.secondary)
                            .truncate()
                            .child(selector.clone()),
                    )
                    .child(
                        div()
                            .id(id.clone())
                            .role(Role::Button)
                            .accessibility_id(id)
                            .aria_label(crate::ui::settings::strings::t("browser.boost_editor.remove_hidden_element"))
                            .absolute()
                            .left(px(CONTENT - 20.))
                            .top(px((ZAPPED_ROW - 20.) / 2.))
                            .size(px(20.))
                            .rounded(px(BUTTON_RADIUS))
                            .when(hovered, |button| button.bg(palette.button))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(glyph.path)
                                    .w(glyph.size.width)
                                    .h(glyph.size.height)
                                    .text_color(palette.secondary),
                            )
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                this.set_hovered(hover_id.clone(), *hovered, cx)
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let removed = removed.clone();
                                this.change(cx, |boost| boost.zapped_selectors.retain(|selector| *selector != removed));
                            })),
                    ),
            );
        }
        list = list.child(rows);
        list.into_any_element()
    }
}

impl Render for BoostEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_window(window);
        let dark = matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
        let stored = self.store.borrow().boost(&self.target.id).cloned();
        let boost = stored.clone().unwrap_or_else(|| self.store.borrow().boost_or_new(&self.target));
        let colors = boost.colors.clone().unwrap_or_else(default_colors);
        let title = boosts::display_title(&boost);
        let title_fit = text_width(&title, 13., FontWeight::SEMIBOLD, window).ceil() + 4. + 12. + 5. + 16.;
        let title_width = title_fit.min(WIDTH - 80.);
        let zoom = boosts::zoom(&boost);
        let mut root = div()
            .id("browser.boost-editor")
            .role(Role::Group)
            .accessibility_id("browser.boost-editor")
            .aria_label(crate::ui::settings::strings::t("browser.share.kind.boost"))
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &DismissBoostEditor, _, cx| cx.emit(BoostEditorEvent::Escape)))
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(crate::platform::popup_card_corner(px(PANEL_RADIUS)))
            .bg(palette.panel)
            .font_family(theme::ui_font_family());
        // The header: Close, the name with its menu, Undo, over a line.
        root = root
            .child(
                self.render_button(
                    Button {
                        id: "close",
                        label: ts("browser.boost_editor.close"),
                        frame: (11., (HEADER - 16.) / 2., 16., 16.),
                        style: ButtonStyle::Round,
                        title: "",
                        symbol: Some("xmark"),
                        active: false,
                        enabled: true,
                        leading: false,
                    },
                    &palette,
                    window,
                    cx,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(BoostEditorEvent::Close))),
            )
            .child(
                self.render_button(
                    Button {
                        id: "title",
                        label: ts("browser.boost_editor.rename"),
                        frame: ((WIDTH - title_width) / 2., (HEADER - 24.) / 2., title_width, 24.),
                        style: ButtonStyle::Plain,
                        title: &title,
                        symbol: Some("chevron.down"),
                        active: false,
                        enabled: true,
                        leading: false,
                    },
                    &palette,
                    window,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_title_menu(((WIDTH - title_width) / 2., (HEADER - 24.) / 2. + 24. + 4.), window, cx)
                })),
            )
            .child(
                self.render_button(
                    Button {
                        id: "undo",
                        label: ts("browser.boost_editor.undo"),
                        frame: (WIDTH - 11. - 22., (HEADER - 22.) / 2., 22., 22.),
                        style: ButtonStyle::Plain,
                        title: "",
                        symbol: Some("arrow.counterclockwise"),
                        active: false,
                        enabled: !self.undo.is_empty(),
                        leading: false,
                    },
                    &palette,
                    window,
                    cx,
                )
                .when(self.undo.is_empty(), |button| button.opacity(0.4))
                .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
            )
            .child(div().absolute().left(px(0.)).top(px(HEADER - 1.)).w(px(WIDTH)).h(px(1.)).bg(palette.border));
        root = root.child(self.render_wheel(&boost, &palette, dark, window));
        let mut y = HEADER + GAP + CONTENT + GAP;
        let tool_width = (CONTENT - TOOL_GAP * 2.) / 3.;
        let tools: [(&str, &str, &str, bool, bool); 3] = [
            (
                "invert",
                ts("browser.boost_editor.invert"),
                if colors.inverts_lightness { "lightbulb.fill" } else { "lightbulb" },
                colors.inverts_lightness,
                true,
            ),
            ("advanced", ts("browser.boost_editor.advanced"), "slider.horizontal.3", self.advanced, true),
            ("reset-colors", ts("browser.boost_editor.reset_colors"), "nosign", false, boost.colors.is_some()),
        ];
        for (index, (id, label, glyph, active, enabled)) in tools.into_iter().enumerate() {
            let button = self.render_button(
                Button {
                    id,
                    label,
                    frame: (INSET + index as f32 * (tool_width + TOOL_GAP), y, tool_width, ROW),
                    style: ButtonStyle::Filled,
                    title: "",
                    symbol: Some(glyph),
                    active,
                    enabled,
                    leading: false,
                },
                &palette,
                window,
                cx,
            );
            root = root.child(button.on_click(cx.listener(move |this, _, _, cx| match index {
                0 => this.change_colors(cx, |colors| colors.inverts_lightness = !colors.inverts_lightness),
                1 => {
                    this.advanced = !this.advanced;
                    cx.emit(BoostEditorEvent::Layout);
                    cx.notify();
                }
                _ if enabled => this.change(cx, |boost| boost.colors = None),
                _ => {}
            })));
        }
        y += ROW + GAP;
        if self.advanced {
            let saturation_enabled = colors.tint.is_some();
            root = root
                .child(self.render_slider(0, colors.contrast, true, &palette, dark))
                .child(self.render_slider(1, colors.brightness, true, &palette, dark))
                .child(self.render_slider(2, colors.original_saturation, saturation_enabled, &palette, dark));
            y += SLIDER_ROW * 3. + GAP - 4.;
        }
        root = root.child(self.render_fonts(y, boost.font_family.as_deref(), &palette, cx));
        y += FONT_GRID_HEIGHT + GAP;
        let pair = (CONTENT - PAIR_GAP) / 2.;
        let size_title = if zoom == 1. { t("browser.boost_editor.size") } else { percent(zoom) };
        let case_title = boost.text_case.map_or(ts("browser.boost_editor.case"), case_title);
        let size_y = y;
        root = root
            .child(
                self.render_button(
                    Button {
                        id: "size",
                        label: ts("browser.boost_editor.size_help"),
                        frame: (INSET, y, pair, ROW),
                        style: ButtonStyle::Filled,
                        title: &size_title,
                        symbol: None,
                        active: zoom != 1.,
                        enabled: true,
                        leading: false,
                    },
                    &palette,
                    window,
                    cx,
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_size_menu((INSET, size_y + ROW + 4.), window, cx)),
                ),
            )
            .child(
                self.render_button(
                    Button {
                        id: "case",
                        label: ts("browser.boost_editor.case_help"),
                        frame: (INSET + pair + PAIR_GAP, y, pair, ROW),
                        style: ButtonStyle::Filled,
                        title: case_title,
                        symbol: None,
                        active: boost.text_case.is_some(),
                        enabled: true,
                        leading: false,
                    },
                    &palette,
                    window,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_case_menu((INSET + pair + PAIR_GAP, size_y + ROW + 4.), window, cx)
                })),
            );
        y += ROW + GAP;
        root = root.child(
            self.render_button(
                Button {
                    id: "zap",
                    label: ts("browser.boost_editor.zap"),
                    frame: (INSET, y, CONTENT, ROW),
                    style: ButtonStyle::Filled,
                    title: ts("browser.boost_editor.zap"),
                    symbol: Some("bolt.fill"),
                    active: self.zapping,
                    enabled: self.zapping || self.can_zap,
                    leading: true,
                },
                &palette,
                window,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.zapping || this.can_zap {
                    cx.emit(BoostEditorEvent::ToggleZap);
                }
            })),
        );
        y += ROW;
        if self.zapping {
            let hint = zap_hint_height(window);
            root = root.child(
                div()
                    .absolute()
                    .left(px(INSET + 2.))
                    .top(px(y + 6.))
                    .w(px(CONTENT - 4.))
                    .text_size(px(11.))
                    .line_height(line(11.))
                    .text_color(palette.secondary)
                    .child(zap_hint()),
            );
            y += 6. + hint;
        }
        if !boost.zapped_selectors.is_empty() {
            root = root.child(self.render_zapped(y + 6., &boost.zapped_selectors, &palette, cx));
            y += 6. + boost.zapped_selectors.len().min(ZAPPED_VISIBLE) as f32 * ZAPPED_ROW;
        }
        y += GAP;
        root = root.child(
            self.render_button(
                Button {
                    id: "code",
                    label: ts("browser.boost_editor.code"),
                    frame: (INSET, y, CONTENT, ROW),
                    style: ButtonStyle::Filled,
                    title: ts("browser.boost_editor.code"),
                    symbol: Some("curlybraces"),
                    active: self.code_open,
                    enabled: true,
                    leading: true,
                },
                &palette,
                window,
                cx,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(BoostEditorEvent::ToggleCode))),
        );
        // The panel's edge over everything, its controls placed from the panel's own corner.
        root = root.child(panel_edge(&palette));
        // Drags on the wheel and the sliders go on while the pointer leaves them, so the window's own pointer events
        // drive them.
        let editor = cx.entity().downgrade();
        root.child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let position = |at: Point<Pixels>| (f32::from(at.x), f32::from(at.y));
                    let down = editor.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        if phase.bubble() && event.button == MouseButton::Left {
                            down.update(cx, |this, cx| this.mouse_down(position(event.position), cx)).ok();
                        }
                    });
                    let moved = editor.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                            moved.update(cx, |this, cx| this.drag_to(position(event.position), cx)).ok();
                        }
                    });
                    let up = editor.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() && event.button == MouseButton::Left {
                            up.update(cx, |this, cx| this.mouse_up(cx)).ok();
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

// MARK: - Code

#[derive(Clone, Debug, PartialEq)]
pub enum BoostCodeEvent {
    Css(String),
    JavaScript(String),
    Close,
}

/// A Boost's own CSS and JavaScript, as the AppKit interface's `BrowserBoostCodeViewController`: one tab each, 380 by
/// 440 pt. CSS applies 0.3 s after typing stops; JavaScript is saved when its editor loses the keyboard, the tab
/// changes or the panel closes, and reloads the site's pages.
pub struct BoostCode {
    css: Entity<CodeEditor>,
    java_script: Entity<CodeEditor>,
    shows_css: bool,
    hovered_close: bool,
    css_commit: Option<Task<()>>,
    /// What each was last saved as.
    saved: (String, String),
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<BoostCodeEvent> for BoostCode {}

impl BoostCode {
    pub fn new(boost: &CoreBoost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let palette = Palette::for_window(window);
        let make = |text: &str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut editor = CodeEditor::new(text, 12., (11., 8.), window, cx);
                editor.text_color = palette.label.into();
                editor.cursor_color = palette.label.into();
                editor
            })
        };
        let css = make(&boost.css, window, cx);
        let java_script = make(&boost.java_script, window, cx);
        css.update(cx, |editor, _| editor.accessibility = Some(("browser.boost-editor.css".into(), "CSS".into())));
        java_script.update(cx, |editor, _| {
            editor.accessibility = Some(("browser.boost-editor.javascript".into(), "JavaScript".into()))
        });
        let subscriptions = vec![
            cx.subscribe_in(&css, window, |this, _, event: &CodeEditorEvent, window, cx| match event {
                CodeEditorEvent::Changed => {
                    this.css_commit = Some(cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(CSS_COMMIT_DELAY).await;
                        this.update(cx, |this, cx| this.commit_css(cx)).ok();
                    }));
                }
                CodeEditorEvent::Blurred => this.commit_css(cx),
                CodeEditorEvent::Submitted => {}
            }),
            cx.subscribe_in(&java_script, window, |this, _, event: &CodeEditorEvent, _, cx| {
                if *event == CodeEditorEvent::Blurred {
                    this.commit_java_script(cx);
                }
            }),
        ];
        Self {
            css,
            java_script,
            shows_css: true,
            hovered_close: false,
            css_commit: None,
            saved: (boost.css.clone(), boost.java_script.clone()),
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let editor = if self.shows_css { &self.css } else { &self.java_script };
        window.focus(&editor.focus_handle(cx), cx);
    }

    /// The editor of the tab shown.
    pub fn shown_editor(&self) -> Entity<CodeEditor> {
        if self.shows_css { self.css.clone() } else { self.java_script.clone() }
    }

    /// Saves typed CSS and JavaScript that are not saved yet.
    pub fn commit_pending(&mut self, cx: &mut Context<Self>) {
        self.commit_css(cx);
        self.commit_java_script(cx);
    }

    fn commit_css(&mut self, cx: &mut Context<Self>) {
        self.css_commit = None;
        let css = self.css.read(cx).text().to_owned();
        if css != self.saved.0 {
            self.saved.0 = css.clone();
            cx.emit(BoostCodeEvent::Css(css));
        }
    }

    fn commit_java_script(&mut self, cx: &mut Context<Self>) {
        let java_script = self.java_script.read(cx).text().to_owned();
        if java_script != self.saved.1 {
            self.saved.1 = java_script.clone();
            cx.emit(BoostCodeEvent::JavaScript(java_script));
        }
    }

    fn show_tab(&mut self, css: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending(cx);
        self.shows_css = css;
        self.focus_editor(window, cx);
        cx.notify();
    }
}

impl Render for BoostCode {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_window(window);
        let (width, height) = CODE_SIZE;
        let close = symbol("xmark", 7., Weight::Bold);
        // The small segmented control, sized to its titles: the chosen segment lighter.
        let segment = |title: &str, window: &Window| text_width(title, 13., FontWeight::NORMAL, window).ceil() + 17.;
        let css_width = segment("CSS", window);
        let java_script_width = segment("JavaScript", window);
        let tabs_width = css_width + java_script_width + 2.;
        let tabs_x = (width - tabs_width) / 2.;
        let dark = matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
        let (tabs_fill, chosen_fill) = if dark {
            (rgba(1., 1., 1., 0.07), rgba(1., 1., 1., 0.17))
        } else {
            (rgba(0., 0., 0., 0.06), rgba(1., 1., 1., 1.))
        };
        let tab = |id: &'static str, title: &'static str, x: f32, w: f32, selected: bool| {
            div()
                .id(id)
                .role(Role::Tab)
                .accessibility_id(id)
                .aria_label(title)
                .aria_selected(selected)
                .absolute()
                .left(px(x))
                .top(px(1.))
                .w(px(w))
                .h(px(18.))
                .rounded(px(5.))
                .when(selected, |tab| tab.bg(chosen_fill))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(palette.label)
                .child(title)
        };
        let shown = if self.shows_css { self.css.clone() } else { self.java_script.clone() };
        let detail = if self.shows_css {
            ts("browser.boost_editor.css_detail")
        } else {
            ts("browser.boost_editor.javascript_detail")
        };
        div()
            .id("browser.boost-editor.code-panel")
            .role(Role::Group)
            .accessibility_id("browser.boost-editor.code-panel")
            .aria_label(crate::ui::settings::strings::t("browser.boost_editor.code"))
            .key_context("BoostCode")
            .on_action(cx.listener(|_, _: &DismissBoostEditor, _, cx| cx.emit(BoostCodeEvent::Close)))
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(crate::platform::popup_card_corner(px(PANEL_RADIUS)))
            .bg(palette.panel)
            .font_family(theme::ui_font_family())
            .child(panel_edge(&palette))
            .child(
                div()
                    .id("browser.boost-editor.code-close")
                    .role(Role::Button)
                    .accessibility_id("browser.boost-editor.code-close")
                    .aria_label(crate::ui::settings::strings::t("browser.reader.close"))
                    .absolute()
                    .left(px(12.))
                    .top(px(13.))
                    .size(px(16.))
                    .rounded(px(8.))
                    .bg(if self.hovered_close { palette.button_hover } else { palette.button })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg().path(close.path).w(close.size.width).h(close.size.height).text_color(palette.secondary),
                    )
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.hovered_close = *hovered;
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.commit_pending(cx);
                        cx.emit(BoostCodeEvent::Close);
                    })),
            )
            .child(
                div()
                    .id("browser.boost-editor.code-tabs")
                    .role(Role::TabList)
                    .accessibility_id("browser.boost-editor.code-tabs")
                    .absolute()
                    .left(px(tabs_x))
                    .top(px(10.))
                    .w(px(tabs_width))
                    .h(px(20.))
                    .rounded(px(6.))
                    .bg(tabs_fill)
                    .child(
                        tab("browser.boost-editor.code-tab.css", "CSS", 1., css_width, self.shows_css)
                            .on_click(cx.listener(|this, _, window, cx| this.show_tab(true, window, cx))),
                    )
                    .child(
                        tab(
                            "browser.boost-editor.code-tab.javascript",
                            "JavaScript",
                            1. + css_width,
                            java_script_width,
                            !self.shows_css,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.show_tab(false, window, cx))),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .top(px(42.))
                    .w(px(width - 24.))
                    .h(px(height - 42. - 48.))
                    .rounded(px(BUTTON_RADIUS))
                    .overflow_hidden()
                    .bg(palette.card)
                    .child(shown),
            )
            .child(
                div()
                    .absolute()
                    .left(px(14.))
                    .top(px(height - 48. + 8.))
                    .w(px(width - 28.))
                    .text_size(px(11.))
                    .line_height(line(11.))
                    .text_color(palette.secondary)
                    .child(detail),
            )
    }
}

/// A panel's half-point edge, drawn over its content: a border of its own would move the content in.
fn panel_edge(palette: &Palette) -> impl IntoElement {
    div()
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .size_full()
        .rounded(crate::platform::popup_card_corner(px(PANEL_RADIUS)))
        .border(px(0.5))
        .border_color(palette.border)
}

/// Where a panel of `size` goes for an editor centered on `edge` (the window's trailing edge, halfway down), kept
/// inside `visible` less the inset.
pub fn placed(origin: Point<Pixels>, size: (f32, f32), visible: Option<Bounds<Pixels>>) -> Bounds<Pixels> {
    let mut x = f32::from(origin.x);
    let mut y = f32::from(origin.y);
    if let Some(visible) = visible {
        let (left, top) = (f32::from(visible.left()) + SCREEN_INSET, f32::from(visible.top()) + SCREEN_INSET);
        let (right, bottom) = (f32::from(visible.right()) - SCREEN_INSET, f32::from(visible.bottom()) - SCREEN_INSET);
        x = x.min(right - size.0).max(left);
        y = y.min(bottom - size.1).max(top);
    }
    // Whole points, as AppKit's window frames land.
    Bounds::new(point(px(x.round()), px(y.round())), gpui::size(px(size.0), px(size.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_grows_with_its_controls_as_the_mac_lays_them_out() {
        assert_eq!(height(false, None, 0), 567.);
        assert_eq!(height(true, None, 0), 567. + 120.);
        assert_eq!(height(false, Some(26.), 2), 567. + 32. + 50.);
        // Five rows show; more scroll.
        assert_eq!(height(false, None, 9), height(false, None, 5));
    }

    #[test]
    fn a_puck_sits_at_its_hue_and_picks_it_back() {
        let (x, y) = puck_center(90., 1.);
        assert!((x - CONTENT / 2.).abs() < 0.01);
        assert!((y - (CONTENT / 2. + reach() as f32)).abs() < 0.01);
        let tint = tint_at((x, y), 30.);
        assert!((tint.hue - 90.).abs() < 0.01);
        assert!((tint.saturation - 1.).abs() < 0.01);
    }

    #[test]
    fn sliders_read_the_pointer_across_their_track() {
        assert_eq!(BoostEditor::slider_value(INSET, 0), 0.5);
        assert_eq!(BoostEditor::slider_value(INSET + CONTENT, 1), 1.5);
        assert!((BoostEditor::slider_value(INSET + CONTENT / 2., 2) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_wheel_draws_its_frame_and_inside() {
        let palette = Palette::new(false);
        assert!(wheel_image(None, &palette, 2.).is_some());
        let tint = core::boost_tint(200., 0.6, 30.);
        assert!(wheel_image(Some(&tint), &palette, 2.).is_some());
    }
}

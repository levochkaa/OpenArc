//! Chrome buttons scale their fill and symbols together on press. Some symbols also move or rotate.

use gpui::{
    App, Div, ElementId, InteractiveElement as _, MouseButton, Pixels, Rgba, Stateful, Transformation, Window, div,
    point, prelude::*, px, radians, svg,
};

use super::{
    motion::{Animated, Curve},
    symbols::{Weight, symbol},
    theme::{self, Theme},
};

/// How a press moves the symbol.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PressEffect {
    None,
    Up,
    Down,
    Left,
    Right,
    Compress,
    RotateClockwise,
}

/// A button's look, `BrowserNativeChromeButtonStyle` field for field.
#[derive(Clone, Copy, Debug)]
pub struct ButtonStyle {
    pub size: Pixels,
    pub width: Option<Pixels>,
    pub corner_radius: Pixels,
    pub symbol_size: f32,
    pub symbol_weight: Weight,
    pub foreground: Rgba,
    pub hover_background: Rgba,
    pub pressed_background: Option<Rgba>,
    /// A fill shown without hover, under the hover one.
    pub resting_background: Option<Rgba>,
    pub pressed_foreground: Option<Rgba>,
    pub disabled_foreground: Option<Rgba>,
    /// Use 1. for the default compression of the press effect.
    pub pressed_scale: f32,
    pub hover_curve: Curve,
    pub press_curve: Curve,
    /// A press on the button is the button's alone, as an `NSButton` takes its mouse down from its superview: what
    /// holds it does not see it.
    pub swallows_press: bool,
}

pub(super) const COMMAND_BAR_CLOSE_SIZE: Pixels = px(24.);

impl ButtonStyle {
    fn content_scale(&self, effect: PressEffect, press: f32) -> f32 {
        let target = if self.pressed_scale != 1. {
            self.pressed_scale
        } else if effect == PressEffect::Compress {
            0.9
        } else {
            0.95
        };
        1. - (1. - target) * press
    }

    fn base(theme: &Theme, size: Pixels, corner_radius: Pixels, symbol_size: f32, weight: Weight) -> Self {
        Self {
            size,
            width: None,
            corner_radius,
            symbol_size,
            symbol_weight: weight,
            foreground: theme.secondary_text,
            hover_background: theme.row_hover,
            pressed_background: None,
            resting_background: None,
            pressed_foreground: None,
            disabled_foreground: None,
            pressed_scale: 1.,
            hover_curve: Curve::HOVER,
            press_curve: Curve::PRESS,
            swallows_press: false,
        }
    }

    /// The sidebar header's toggle, Back, Forward and Reload.
    pub fn sidebar_navigation(theme: &Theme) -> Self {
        Self {
            foreground: theme.sidebar_chrome_foreground,
            hover_background: theme.sidebar_chrome_hover,
            pressed_background: Some(theme.sidebar_chrome_pressed),
            pressed_foreground: Some(theme.sidebar_chrome_pressed_foreground),
            disabled_foreground: Some(theme.sidebar_chrome_disabled_foreground),
            ..Self::base(
                theme,
                theme::SIDEBAR_CHROME_BUTTON_SIZE,
                theme::SIDEBAR_CHROME_BUTTON_RADIUS,
                theme::SIDEBAR_CHROME_SYMBOL_SIZE,
                Weight::Regular,
            )
        }
    }

    /// A Space's icon in the footer's dock.
    pub fn sidebar_dock_space(theme: &Theme) -> Self {
        Self {
            foreground: theme.sidebar_dock_foreground,
            hover_background: theme.sidebar_chrome_hover,
            pressed_foreground: Some(theme.sidebar_chrome_pressed_foreground),
            pressed_scale: 0.95,
            hover_curve: Curve::STANDARD,
            press_curve: Curve::DOCK_PRESS,
            ..Self::base(
                theme,
                theme::SIDEBAR_CHROME_BUTTON_SIZE,
                theme::SIDEBAR_CHROME_BUTTON_RADIUS,
                theme::SIDEBAR_CHROME_SYMBOL_SIZE,
                Weight::Regular,
            )
        }
    }

    /// The footer's Library, New Space and + buttons.
    pub fn sidebar_dock_action(theme: &Theme) -> Self {
        Self { foreground: theme.sidebar_chrome_foreground, ..Self::sidebar_dock_space(theme) }
    }

    /// A row's close button.
    pub fn sidebar_close(theme: &Theme) -> Self {
        Self {
            foreground: theme.row_close_foreground,
            hover_background: theme.row_close_hover,
            pressed_background: Some(theme.sidebar_chrome_pressed),
            pressed_foreground: Some(theme.sidebar_chrome_pressed_foreground),
            pressed_scale: theme::CLOSE_BUTTON_PRESSED_SCALE,
            ..Self::base(theme, theme::CLOSE_BUTTON_SIZE, px(6.), 11., Weight::Bold)
        }
    }

    /// Close beside a small window's query, matching BrowserNativeChromeButtonStyle.commandBarClose.
    pub(super) fn command_bar_close(theme: &Theme) -> Self {
        let label: Rgba = if theme.dark { gpui::white() } else { gpui::black() }.into();
        Self {
            foreground: Rgba { a: 0.6, ..label },
            hover_background: Rgba { a: 0.06, ..label },
            resting_background: Some(Rgba { a: 0.085, ..label }),
            pressed_scale: theme::CLOSE_BUTTON_PRESSED_SCALE,
            ..Self::base(theme, COMMAND_BAR_CLOSE_SIZE, px(6.), 11., Weight::Semibold)
        }
    }

    /// A toolbar's buttons, as an installed site's window has them.
    pub fn chrome(theme: &Theme) -> Self {
        Self::base(theme, theme::CHROME_BUTTON_SIZE, px(9.), 13.5, Weight::Semibold)
    }

    /// The page-colored toolbar has wider, shorter targets. The icon keeps its own aspect ratio.
    pub fn toolbar(theme: &Theme, page_style: bool) -> Self {
        let mut style = Self::chrome(theme);
        if page_style {
            style.width = Some(px(openarc_core::toolbar::PAGE_BUTTON_WIDTH));
            style.size = px(24.);
            style.disabled_foreground = Some(theme.sidebar_chrome_disabled_foreground);
        }
        style
    }

    pub fn width(&self) -> Pixels {
        self.width.unwrap_or(self.size)
    }

    /// The address row's actions.
    pub fn current_url(theme: &Theme) -> Self {
        Self {
            foreground: theme.sidebar_chrome_foreground,
            hover_background: theme.current_url_button_hover,
            pressed_scale: theme::CLOSE_BUTTON_PRESSED_SCALE,
            ..Self::base(theme, px(28.), px(9.), 14., Weight::Semibold)
        }
    }
}

/// Per-button motion, kept across frames by the button's id.
pub struct ButtonMotion {
    hover: Animated,
    press: Animated,
    /// The symbol shown, and the one it replaced while they dissolve into each other.
    symbol: String,
    previous_symbol: Option<String>,
    dissolve: Animated,
    /// The angles of a bar glyph's two bars ([`bar_angles`]).
    bars: [Animated; 2],
    /// Held down since a press on the button: the pointer dragged out lets the button go, and back in presses it
    /// again, as `NSButton` tracks the mouse until it comes up.
    armed: bool,
}

/// The angles of the two bars a plus, a cross or a minus is made of, which turn as one becomes another; none for
/// other glyphs.
fn bar_angles(name: &str) -> Option<[f32; 2]> {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
    match name {
        "drawn.plus" => Some([0., FRAC_PI_2]),
        "drawn.xmark" => Some([FRAC_PI_4, -FRAC_PI_4]),
        "drawn.minus" => Some([0., 0.]),
        _ => None,
    }
}

/// `angle`, or a half turn or more from it, where a bar looks the same: the nearest to `current`. So the plus turns
/// whole into the cross, and the minus opens into it.
fn nearest_bar_angle(angle: f32, current: f32) -> f32 {
    use std::f32::consts::PI;
    angle + ((current - angle) / PI).round() * PI
}

/// Reload and Stop dissolve into each other in place; Copy Link's link and check do too, on curves of their own.
fn dissolves(from: &str, to: &str) -> bool {
    let reload = ["xmark", "arrow.clockwise"];
    let copy = ["link", "checkmark"];
    (reload.contains(&from) && reload.contains(&to)) || (copy.contains(&from) && copy.contains(&to))
}

/// How far the old symbol has gone and the new one come at `progress` of the change to `to`, as AppKit's
/// `BrowserNativeChromeButton` draws them: the check replaces the link quickly, slowing down, and arrives after a
/// pause; the link's return is gentler and sooner. Reload and Stop cross-fade evenly.
fn dissolve_amounts(to: &str, progress: f32) -> (f32, f32) {
    match to {
        "checkmark" | "link" => {
            let out = if to == "checkmark" {
                let linear = (progress / 0.25).min(1.);
                1. - (1. - linear).powi(2)
            } else {
                let linear = (progress / 0.4).min(1.);
                linear * linear * (3. - 2. * linear)
            };
            let start = if to == "checkmark" { 0.45 } else { 0.11 };
            let linear = ((progress - start) / (1. - start)).clamp(0., 1.);
            (out, 1. - (1. - linear).powi(3))
        }
        _ => (progress, progress),
    }
}

fn mix(from: Rgba, to: Rgba, fraction: f32) -> Rgba {
    let fraction = fraction.clamp(0., 1.);
    Rgba {
        r: from.r + (to.r - from.r) * fraction,
        g: from.g + (to.g - from.g) * fraction,
        b: from.b + (to.b - from.b) * fraction,
        a: from.a + (to.a - from.a) * fraction,
    }
}

/// A button showing `symbol_name`. Add `on_click` and the accessibility id to the result.
#[allow(clippy::too_many_arguments)]
pub fn chrome_button(
    id: impl Into<ElementId>,
    symbol_name: &str,
    style: ButtonStyle,
    effect: PressEffect,
    enabled: bool,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    chrome_button_hovered(id, symbol_name, style, effect, enabled, theme, window, cx, |_, _, _| {})
}

/// [`chrome_button`] that also tells `hovered` when the pointer comes and goes, as for its tooltip: an element
/// takes one hover listener, and the button's motion has it.
#[allow(clippy::too_many_arguments)]
pub fn chrome_button_hovered(
    id: impl Into<ElementId>,
    symbol_name: &str,
    style: ButtonStyle,
    effect: PressEffect,
    enabled: bool,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
    hovered: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    chrome_button_with_icon(id, ButtonIcon::Symbol(symbol_name), style, effect, enabled, theme, window, cx, hovered)
}

pub enum ButtonIcon<'a> {
    Symbol(&'a str),
    Custom(gpui::AnyElement),
}

#[allow(clippy::too_many_arguments)]
pub fn chrome_button_with_icon(
    id: impl Into<ElementId>,
    icon: ButtonIcon<'_>,
    style: ButtonStyle,
    effect: PressEffect,
    enabled: bool,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
    hovered: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (symbol_name, custom) = match icon {
        ButtonIcon::Symbol(name) => (name, None),
        ButtonIcon::Custom(element) => ("", Some(element)),
    };
    let id = id.into();
    let motion = window.use_keyed_state(id.clone(), cx, |_, _| ButtonMotion {
        hover: Animated::new(0.),
        press: Animated::new(0.),
        symbol: symbol_name.to_owned(),
        previous_symbol: None,
        dissolve: Animated::new(1.),
        bars: bar_angles(symbol_name).unwrap_or_default().map(Animated::new),
        armed: false,
    });
    motion.update(cx, |motion, _| {
        // The bars turn between the plus, the cross and the minus (spring 0.3 s / 0.6), as AppKit's do.
        if let Some(angles) = bar_angles(symbol_name) {
            for (bar, angle) in motion.bars.iter_mut().zip(angles) {
                bar.set(nearest_bar_angle(angle, bar.target()), Curve::CLOSE_GLYPH);
            }
        }
        if motion.symbol != symbol_name {
            let previous = std::mem::replace(&mut motion.symbol, symbol_name.to_owned());
            if dissolves(&previous, symbol_name) {
                motion.previous_symbol = Some(previous);
                motion.dissolve.jump(0.);
                motion.dissolve.set(
                    1.,
                    match symbol_name {
                        "checkmark" => Curve::COPY,
                        "link" => Curve::COPY_RESET,
                        _ => Curve::RELOAD_DISSOLVE,
                    },
                );
            }
        }
    });
    let (hover, press, dissolve, previous_symbol, running) = {
        let motion = motion.read(cx);
        let dissolve = motion.dissolve.value();
        (
            motion.hover.value(),
            motion.press.value(),
            dissolve,
            motion.previous_symbol.clone().filter(|_| dissolve < 1.),
            motion.hover.is_running()
                || motion.press.is_running()
                || motion.dissolve.is_running()
                || motion.bars.iter().any(Animated::is_running),
        )
    };
    if running {
        window.request_animation_frame();
    }
    let press = if enabled { press } else { 0. };
    // As the AppKit buttons track the pointer only in the key window, a window in the background shows no hover.
    let hover = if enabled && crate::agent::shows_hover(window) { hover } else { 0. };

    // The hover fill darkens toward the pressed fill and draws in a little while pressed.
    let hover_alpha = style.hover_background.a;
    let pressed_alpha = style.pressed_background.map_or(hover_alpha, |pressed| pressed.a);
    let fill = Rgba { a: (hover_alpha + (pressed_alpha - hover_alpha) * press) * hover, ..style.hover_background };
    let button_height = style.size;
    let button_width = style.width();
    let corner_radius = style.corner_radius;

    let tint = if !enabled {
        // A disabled `NSButton` draws its tinted image at half its opacity again.
        let disabled = style.disabled_foreground.unwrap_or(theme.button_disabled_foreground);
        Rgba { a: disabled.a * 0.5, ..disabled }
    } else {
        mix(style.foreground, style.pressed_foreground.unwrap_or(theme.chrome_button_pressed_foreground), press)
    };
    let mut transformation = Transformation::default();
    match effect {
        PressEffect::Up => transformation = transformation.with_translation(point(px(0.), px(-2. * press))),
        PressEffect::Down => transformation = transformation.with_translation(point(px(0.), px(2. * press))),
        PressEffect::Left => transformation = transformation.with_translation(point(px(-2. * press), px(0.))),
        PressEffect::Right => transformation = transformation.with_translation(point(px(2. * press), px(0.))),
        PressEffect::RotateClockwise => {
            transformation = transformation.with_rotation(radians(std::f32::consts::FRAC_PI_2 * press))
        }
        PressEffect::Compress | PressEffect::None => {}
    }

    let hovered = std::rc::Rc::new(hovered);
    let on_hover = {
        let motion = motion.clone();
        let hovered = hovered.clone();
        let curve = style.hover_curve;
        let press_curve = style.press_curve;
        move |is_hovered: &bool, window: &mut Window, cx: &mut App| {
            let follows = motion.update(cx, |motion, cx| {
                // While held, GPUI reports no hover; the press follows the pointer instead (`tracking` below), and
                // the hover fill and the tooltip stay as they were, as an `NSButton` tracking the mouse gets no hover
                // events.
                if motion.armed {
                    return false;
                }
                motion.hover.set(if *is_hovered { 1. } else { 0. }, curve);
                motion.press.set(0., press_curve);
                cx.notify();
                true
            });
            if follows {
                hovered(is_hovered, window, cx);
            }
        }
    };
    // Held down, the press lets go as the pointer leaves the button and comes back as it returns. The hover fill a
    // press kept goes with the next move off the button after the release, as AppKit's tracking reports the exit
    // only then.
    let tracks = {
        let motion = motion.read(cx);
        motion.armed || motion.hover.target() != 0.
    };
    let tracking = {
        let motion = motion.clone();
        let hovered = hovered.clone();
        let hover_curve = style.hover_curve;
        let press_curve = style.press_curve;
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let motion = motion.clone();
                let hovered = hovered.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Bubble {
                        return;
                    }
                    let inside = bounds.contains(&event.position);
                    let left = motion.update(cx, |motion, cx| {
                        if motion.armed && event.pressed_button == Some(MouseButton::Left) {
                            let target = if inside { 1. } else { 0. };
                            if motion.press.target() != target {
                                motion.press.set(target, press_curve);
                                cx.notify();
                            }
                            false
                        } else if !motion.armed && !inside && motion.hover.target() != 0. {
                            motion.hover.set(0., hover_curve);
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    });
                    if left {
                        hovered(&false, window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full()
    };
    let press_down = {
        let motion = motion.clone();
        let curve = style.press_curve;
        let swallows = style.swallows_press;
        move |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| {
            motion.update(cx, |motion, cx| {
                motion.armed = true;
                motion.press.set(1., curve);
                cx.notify();
            });
            if swallows {
                cx.stop_propagation();
            }
        }
    };
    // A click that opens a popover can stop propagation before a bubbling mouse-up reaches the
    // button. End tracking in capture on both sides of the hitbox so the next exit can clear hover.
    let release = |motion: gpui::Entity<ButtonMotion>, curve: Curve| {
        move |event: &gpui::MouseUpEvent, _: &mut Window, cx: &mut App| {
            if event.button != MouseButton::Left || !motion.read(cx).armed {
                return;
            }
            motion.update(cx, |motion, cx| {
                motion.armed = false;
                motion.press.set(0., curve);
                cx.notify();
            });
        }
    };

    // Only children scale at paint time. Keep both fills inside, and the hitbox at its full size.
    div()
        .scale_content(style.content_scale(effect, press))
        .id(id)
        .when(!enabled, |button| button.aria_disabled(true))
        .relative()
        .flex_none()
        .w(button_width)
        .h(button_height)
        .when_some(style.resting_background, |button, resting| {
            button.child(div().absolute().size_full().rounded(corner_radius).bg(resting))
        })
        .child(div().absolute().size_full().rounded(corner_radius).bg(fill))
        .when_some(previous_symbol, |button, previous| {
            let (gone, _) = dissolve_amounts(symbol_name, dissolve);
            let old = symbol(&crate::ui::theme::themed_symbol(&previous), style.symbol_size, style.symbol_weight);
            button.child(
                svg()
                    .path(old.path)
                    .absolute()
                    .left((button_width - old.size.width) / 2.)
                    .top((button_height - old.size.height) / 2.)
                    .w(old.size.width)
                    .h(old.size.height)
                    .text_color(tint)
                    .with_transformation(transformation.clone().with_alpha(1. - gone)),
            )
        })
        .map(|button| {
            if let Some(icon) = custom {
                return button.child(div().absolute().inset_0().flex().items_center().justify_center().child(icon));
            }
            if bar_angles(symbol_name).is_some() {
                let now = crate::clock::Instant::now();
                let [first, second] = motion.read(cx).bars.each_ref().map(|bar| bar.value_at(now));
                // Square to each other the bars are drawn as one shape, so a translucent tint does not add up where
                // they cross.
                let square = ((second - first).sin().abs() - 1.).abs() < 0.001;
                let (glyph, angles) =
                    if square { ("drawn.plus", vec![first]) } else { ("drawn.minus", vec![first, second]) };
                let bar = symbol(glyph, style.symbol_size, style.symbol_weight);
                return button.children(angles.into_iter().map(|angle| {
                    svg()
                        .path(bar.path.clone())
                        .absolute()
                        .left((button_width - bar.size.width) / 2.)
                        .top((button_height - bar.size.height) / 2.)
                        .w(bar.size.width)
                        .h(bar.size.height)
                        .text_color(tint)
                        .with_transformation(transformation.clone().with_rotation(gpui::radians(angle)))
                }));
            }
            let name = crate::ui::theme::themed_symbol(symbol_name);
            let glyph = symbol(&name, style.symbol_size, style.symbol_weight);
            button.child(
                svg()
                    .path(glyph.path)
                    .absolute()
                    .left((button_width - glyph.size.width) / 2.)
                    .top((button_height - glyph.size.height) / 2. + px(glyph_offset(&name, cfg!(target_os = "macos"))))
                    .w(glyph.size.width)
                    .h(glyph.size.height)
                    .text_color(tint)
                    .with_transformation(transformation.with_alpha(dissolve_amounts(symbol_name, dissolve).1)),
            )
        })
        .on_hover(on_hover)
        .when(enabled, |button| {
            button
                .when(tracks, |button| button.child(tracking))
                .on_mouse_down(MouseButton::Left, press_down)
                .capture_any_mouse_up(release(motion.clone(), style.press_curve))
                .on_mouse_up_out(MouseButton::Left, release(motion.clone(), style.press_curve))
        })
}

// The ink in the macOS compose symbol sits below its optical center. Move only
// that image, leaving themed replacements, hover bounds and hit testing alone.
fn glyph_offset(name: &str, macos: bool) -> f32 {
    if macos && name == "square.and.pencil" { -1. } else { 0. }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_changes_the_target_without_stretching_the_symbol() {
        for theme in [Theme::light(), Theme::dark()] {
            let page = ButtonStyle::toolbar(&theme, true);
            let standard = ButtonStyle::toolbar(&theme, false);
            assert_eq!((page.width(), page.size), (px(32.), px(24.)));
            assert_eq!((standard.width(), standard.size), (px(28.), px(28.)));
            assert_eq!(page.symbol_size, standard.symbol_size);
        }
    }

    #[test]
    fn the_plus_turns_whole_into_the_cross_and_back_every_time() {
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
        let turn = |from: [f32; 2], to: &str| {
            let angles = bar_angles(to).unwrap();
            [nearest_bar_angle(angles[0], from[0]), nearest_bar_angle(angles[1], from[1])]
        };
        let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        let plus = bar_angles("drawn.plus").unwrap();
        for _ in 0..3 {
            let cross = turn(plus, "drawn.xmark");
            assert!(near(cross, [FRAC_PI_4, FRAC_PI_2 + FRAC_PI_4]), "{cross:?}");
            assert!(near(turn(cross, "drawn.xmark"), cross));
            assert!(near(turn(cross, "drawn.plus"), plus));
        }
        // The minus still opens into the cross both ways.
        assert!(near(turn([0., 0.], "drawn.xmark"), [FRAC_PI_4, -FRAC_PI_4]));
        assert!(near(turn([FRAC_PI_4, -FRAC_PI_4], "drawn.minus"), [0., 0.]));
    }

    #[test]
    fn only_the_mac_compose_symbol_has_an_optical_offset() {
        assert_eq!(glyph_offset("square.and.pencil", true), -1.);
        assert_eq!(glyph_offset("square.and.pencil", false), 0.);
        assert_eq!(glyph_offset("text.bubble", true), 0.);
        assert_eq!(glyph_offset("theme:compose", true), 0.);
    }

    #[test]
    fn press_uses_one_scale_even_when_the_style_and_effect_both_compress() {
        let theme = Theme::light();
        let dock = ButtonStyle::sidebar_dock_action(&theme);
        assert_eq!(dock.content_scale(PressEffect::Compress, 0.), 1.);
        assert_eq!(dock.content_scale(PressEffect::Compress, 1.), 0.95);
        let close = ButtonStyle::sidebar_close(&theme);
        assert_eq!(close.content_scale(PressEffect::Compress, 1.), theme::CLOSE_BUTTON_PRESSED_SCALE);
        let nav = ButtonStyle::sidebar_navigation(&theme);
        assert_eq!(nav.content_scale(PressEffect::Compress, 1.), 0.9);
        assert_eq!(nav.content_scale(PressEffect::Left, 1.), 0.95);
    }
}

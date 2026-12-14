//! Geometry shared by the two Space theme editors.
use super::*;

pub const DIAL_STEPS: u32 = 21;
const PAD_RADIUS: f64 = 170. - 22.5;

#[uniffi::export(name = "core_space_theme_choosing_swatch")]
pub fn choosing_swatch(theme: CoreSpaceTheme, swatch: CoreThemeSwatch) -> CoreSpaceTheme {
    // Layer black over the window material so the vertical wash remains visible.
    let black = swatch.key == color(0., 0., 0.);
    let count = if black { 3 } else { i64::from(swatch.color_count) };
    CoreSpaceTheme {
        intensity: theme.intensity,
        noise: theme.noise,
        texture: theme.texture,
        mode: theme.mode,
        light_backdrop: black || theme.light_backdrop,
        ..preset(swatch.key, count, swatch.wheel)
    }
}

#[uniffi::export(name = "core_space_theme_command_tint")]
pub fn command_tint(key: CoreThemeColor) -> Option<CoreThemeColor> {
    // The neutral selection has its own contrasting arrow and background.
    (hsl(key.clone()).lightness >= 0.12).then(|| scaled(&key, 0.55))
}

fn offset(theme: &CoreSpaceTheme, index: usize) -> f64 {
    let angles = wheel_offsets(theme.wheel, theme.colors.len() as i64);
    index.checked_sub(1).and_then(|i| angles.get(i)).copied().unwrap_or(0.).to_radians()
}

fn polar(angle: f64, radius: f64) -> CoreThemePadPoint {
    let r = radius.clamp(0., PAD_RADIUS);
    CoreThemePadPoint { x: r * angle.cos(), y: r * angle.sin() }
}

/// Positions relative to the center. Grays still occupy separate places on the wheel.
#[uniffi::export(name = "core_space_theme_pad_positions")]
pub fn pad_positions(theme: &CoreSpaceTheme) -> Vec<CoreThemePadPoint> {
    theme
        .colors
        .iter()
        .enumerate()
        .map(|(index, color)| {
            if let Some(p) = theme.pad_position {
                return polar(p.y.atan2(p.x) + offset(theme, index), p.x.hypot(p.y));
            }
            let hsl = hsl(color.clone());
            let angle = if hsl.saturation == 0. { offset(theme, index) } else { hsl.hue.to_radians() };
            polar(angle, (hsl.lightness - theme.lightness_at_center) / LIGHTNESS_PER_POINT)
        })
        .collect()
}

/// Rotate and resize the whole wheel about its center, keeping the grabbed knob under the pointer.
#[uniffi::export(name = "core_space_theme_drag_knob")]
pub fn drag_knob(theme: CoreSpaceTheme, index: u32, dx: f64, dy: f64) -> CoreSpaceTheme {
    let key = polar(dy.atan2(dx) - offset(&theme, index as usize), dx.hypot(dy));
    let mut next = moving_key(theme, key.x, key.y);
    if hsl(next.colors[0].clone()).saturation == 0. {
        next.pad_position = Some(key);
    }
    next
}

/// Each dot has a unique value. Noon is always zero and the dot just before it is full strength.
fn noise_at(tick: f64) -> f64 {
    tick.rem_euclid(f64::from(DIAL_STEPS)) / f64::from(DIAL_STEPS - 1)
}

#[uniffi::export(name = "core_space_theme_noise_tick")]
pub fn noise_tick(noise: f64) -> u32 {
    (noise.clamp(0., 1.) * f64::from(DIAL_STEPS - 1)).round() as u32
}

/// The pointer and scrolling share the same sequence, including across noon.
#[uniffi::export(name = "core_space_theme_dial_noise")]
pub fn dial_noise(previous: f64, dx: f64, dy: f64) -> f64 {
    if dx.hypot(dy) < 12. {
        return previous;
    }
    let turn = (dy.atan2(dx) / std::f64::consts::TAU + 0.25).rem_euclid(1.);
    noise_at((turn * f64::from(DIAL_STEPS)).round())
}

#[uniffi::export(name = "core_space_theme_scroll_noise")]
pub fn scroll_noise(previous: f64, ticks: i32) -> f64 {
    if ticks == 0 {
        return previous;
    }
    noise_at(f64::from(noise_tick(previous)) + f64::from(ticks))
}

/// One tactile step for each 5% of the wave or one tick of the dial.
#[uniffi::export(name = "core_space_theme_crossed_tick")]
pub fn crossed_tick(previous: f64, value: f64, dial: bool) -> bool {
    if dial {
        return noise_tick(previous) != noise_tick(value);
    }
    let steps = 20.;
    (previous * steps).round() != (value * steps).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dial_snaps_and_wraps_in_both_directions() {
        let mut noise = 0.;
        for (i, direction) in (1..=63).map(|i| (i, 1)).chain((0..63).rev().map(|i| (i, -1))) {
            let turn = f64::from(i) / 21.;
            let angle = (turn - 0.25 + 0.006) * std::f64::consts::TAU;
            let next = dial_noise(noise, 34. * angle.cos(), 34. * angle.sin());
            assert_eq!(next, f64::from(i % 21) / 20.);
            assert_eq!(noise_tick(next), (i % 21) as u32);
            assert!(crossed_tick(noise, next, true));
            assert_eq!(next, scroll_noise(noise, direction));
            noise = next;
        }
        assert_eq!(noise, 0.);
        assert_eq!(scroll_noise(0., -1), 1.);
        assert_eq!(scroll_noise(1., 1), 0.);
        assert_eq!(dial_noise(1., 0., -34.), 0.);
        assert!(!crossed_tick(0., dial_noise(0., -1., -34.), true));
        assert_eq!(dial_noise(0.8, 1., -1.), 0.8);
        assert!(!crossed_tick(0.501, 0.502, false));
        assert!(crossed_tick(0.5, 0.55, false));
    }

    #[test]
    fn every_handle_tracks_the_grab_even_at_zero_saturation() {
        for wheel in [CoreThemeWheel::Analogous, CoreThemeWheel::Complementary] {
            for count in 1..=3 {
                for key in [color(0., 0., 0.), color(1., 1., 1.), color(0.6, 0.4, 0.8)] {
                    let start = preset(key, count, wheel);
                    for index in 0..count {
                        let moved = drag_knob(start.clone(), index as u32, -30., -45.);
                        let restored = from_stored(stored(moved).unwrap()).unwrap();
                        let point = pad_positions(&restored)[index as usize];
                        assert!((point.x + 30.).hypot(point.y + 45.) < 0.01, "{point:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn black_swatch_uses_a_vertical_wash_and_neutral_command_selection() {
        let mut start = fallback(0);
        start.noise = 0.8;
        start.texture = CoreThemeTexture::Denim;
        start.mode = CoreThemeMode::Dark;
        let black = choosing_swatch(start.clone(), presets().pop().unwrap().pop().unwrap());
        assert!(black.light_backdrop);
        assert_eq!(black.noise, start.noise);
        assert_eq!(black.texture, start.texture);
        assert_eq!(black.mode, start.mode);
        assert_eq!(command_tint(black.colors[0].clone()), None);
        assert!(command_tint(start.colors[0].clone()).is_some());
        let image = pixels(black, 1., true, 32).unwrap();
        let red = |offset| f32::from_le_bytes(image.values[offset..offset + 4].try_into().unwrap());
        assert!(red(0) - red(image.values.len() - 16) > 0.1);
    }
}

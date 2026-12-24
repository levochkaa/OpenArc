//! What a Space's theme looks like behind the window: the gradient of its colors for a window's shape, and the
//! paper texture over it. Both interfaces draw these pixels (the AppKit one and the GPUI shell), so the theme
//! looks the same in each.

use crate::bytes::Bytes;

use super::{CoreSpaceTheme, CoreThemeTexture, oklab};

/// Premultiplied pixels in extended sRGB, four little-endian `f32` each (red, green, blue, alpha), row by row
/// from the top.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreThemePixels {
    pub values: Bytes,
    pub width: u32,
    pub height: u32,
}

fn coverage(theme: &CoreSpaceTheme) -> f32 {
    let range = if theme.light_backdrop && theme.colors.len() == 1 { 0.44 } else { 0.55 };
    0.2 + range * theme.intensity as f32
}

fn lab(color: &crate::import::sidebar::CoreThemeColor) -> [f32; 3] {
    let values = oklab(color.clone());
    [values[0], values[1], values[2]]
}

/// How much of the window's blur the light material covers. Under a black theme it fades with the intensity, so a
/// weaker one shows the blur; a paler color keeps the whole material, which keeps its surface light.
fn light_material(lightness: f32, intensity: f32) -> f32 {
    let dark = (1. - lightness / 0.25).clamp(0., 1.);
    let fade = 1. - intensity.clamp(0., 1.).powi(2);
    0.82 * (1. - dark * fade)
}

fn encode(value: f32) -> f32 {
    let magnitude = value.abs();
    let result = if magnitude <= 0.0031308 { magnitude * 12.92 } else { 1.055 * magnitude.powf(1. / 2.4) - 0.055 };
    if value < 0. { -result } else { result }
}

fn encoded_srgb(oklab: [f32; 3]) -> [f32; 3] {
    let l = oklab[0] + 0.396_337_78 * oklab[1] + 0.215_803_76 * oklab[2];
    let m = oklab[0] - 0.105_561_346 * oklab[1] - 0.063_854_17 * oklab[2];
    let s = oklab[0] - 0.089_484_18 * oklab[1] - 1.291_485_5 * oklab[2];
    let (l3, m3, s3) = (l * l * l, m * m * m, s * s * s);
    [
        encode(4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3),
        encode(-1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3),
        encode(-0.0041960863 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3),
    ]
}

/// The theme for a window `aspect` times as wide as it is tall, `width` pixels across. The first color runs
/// into the second along the window's diagonal; a third lies over them, stronger toward the bottom. In dark mode
/// a little black backs the colors, in light mode white.
#[uniffi::export(name = "core_space_theme_pixels")]
pub fn pixels(theme: CoreSpaceTheme, aspect: f64, is_dark: bool, width: u32) -> Option<CoreThemePixels> {
    let width = width.max(1);
    let height = ((width as f64 / aspect.max(0.1)).round() as u32).max(8);
    let sample = gradient(&theme, aspect, is_dark)?;
    let mut values = Vec::with_capacity((width * height * 16) as usize);
    for row in 0..height {
        let v = (row as f32 + 0.5) / height as f32;
        for column in 0..width {
            let u = (column as f32 + 0.5) / width as f32;
            for value in sample(u, v) {
                values.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    Some(CoreThemePixels { values: values.into(), width, height })
}

fn gradient(theme: &CoreSpaceTheme, aspect: f64, is_dark: bool) -> Option<impl Fn(f32, f32) -> [f32; 4]> {
    let first = lab(theme.colors.first()?);
    let second = theme.colors.get(1).map_or(first, lab);
    let overlay = theme.colors.get(2).map(lab);
    let coverage = coverage(theme);
    let backing_color: f32 = if is_dark { 0. } else { 1. };
    let backing_alpha: f32 = if is_dark { (coverage * 0.35).min(0.175) } else { 0.5 };
    // Composite the light material below the backing, leaving room for the native window blur.
    let material = if theme.light_backdrop { light_material(first[0], theme.intensity as f32) } else { 0. };
    let backing_white = backing_color * backing_alpha + material * (1. - backing_alpha);
    let backing_alpha = backing_alpha + material * (1. - backing_alpha);
    // The base axis runs corner to corner in a square of the window's width.
    let shape = (1. / aspect.max(0.1)) as f32;
    let origin_y = 0.5 - 0.5 * shape;
    let axis_length_squared = 1. + shape * shape;
    Some(move |u: f32, v: f32| {
        let along = (u + (v - origin_y) * shape) / axis_length_squared;
        let t = along.clamp(0., 1.) * 1.3333333;
        let mix = t.min(1.);
        let mut color = [0f32; 3];
        for channel in 0..3 {
            color[channel] = first[channel] + (second[channel] - first[channel]) * mix;
        }
        let mut alpha = coverage;
        if let Some(overlay) = overlay {
            let overlay_alpha = v * coverage;
            let combined = overlay_alpha + (1. - overlay_alpha) * alpha;
            let base_share = alpha * (1. - overlay_alpha);
            for channel in 0..3 {
                color[channel] = (overlay[channel] * overlay_alpha + color[channel] * base_share) / combined;
            }
            alpha = combined;
        }
        let rgb = encoded_srgb(color);
        let out_alpha = alpha + backing_alpha * (1. - alpha);
        let backing = backing_white * (1. - alpha);
        [rgb[0] * alpha + backing, rgb[1] * alpha + backing, rgb[2] * alpha + backing, out_alpha]
    })
}

/// Compare both foregrounds against the composited gradient, including the material below it.
/// Use the least contrast across the window so a bright accent alone cannot turn the text black.
#[uniffi::export(name = "core_space_theme_chrome_palette")]
pub fn chrome_palette(theme: &CoreSpaceTheme, window_dark: bool) -> Option<super::CoreThemePalette> {
    use super::{CoreThemeMode, color, luminance, mixed_with_white, scaled};
    let dark = match theme.mode {
        CoreThemeMode::Automatic => window_dark,
        CoreThemeMode::Light => false,
        CoreThemeMode::Dark => true,
    };
    let sample = gradient(theme, 1.6, dark)?;
    let mut low = 1_f64;
    let mut high = 0_f64;
    for u in [0.08, 0.92] {
        for v in [0.05, 0.5, 0.95] {
            let [r, g, b, a] = sample(u, v);
            let base = if window_dark { 0. } else { 1. - a };
            let channel = |c: f32| f64::from((c + base).clamp(0., 1.));
            let l = luminance(color(channel(r), channel(g), channel(b)));
            low = low.min(l);
            high = high.max(l);
        }
    }
    let mut result = super::palette(theme.colors.first()?.clone());
    let dark_ink = (low + 0.05) / 0.05 >= 1.05 / (high + 0.05);
    result.is_light_content = dark_ink;
    result.title = if dark_ink {
        let ink = scaled(&result.shaded_dark, 0.3);
        if (low + 0.05) / (luminance(ink.clone()) + 0.05) >= 4.5 { ink } else { color(0., 0., 0.) }
    } else {
        let ink = mixed_with_white(&result.shaded_dark, 0.85);
        if (luminance(ink.clone()) + 0.05) / (high + 0.05) >= 4.5 { ink } else { color(1., 1., 1.) }
    };
    Some(result)
}

/// A small seeded generator, so textures look the same on every launch and in every interface.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u32 << 24) as f32
    }
}

/// A texture tile's side in points; its pixels are twice that across.
pub const TEXTURE_TILE_POINTS: u32 = 100;

fn texture_name(texture: CoreThemeTexture) -> &'static str {
    match texture {
        CoreThemeTexture::Grain => "grain",
        CoreThemeTexture::Sand => "sand",
        CoreThemeTexture::Denim => "denim",
        CoreThemeTexture::Tweed => "tweed",
    }
}

/// How much each pixel of a texture tile darkens the theme, row by row, for a tile twice
/// [`TEXTURE_TILE_POINTS`] wide.
#[uniffi::export(name = "core_space_theme_texture_darkness")]
pub fn texture_darkness(texture: CoreThemeTexture) -> Vec<f32> {
    let size = (TEXTURE_TILE_POINTS * 2) as usize;
    let mut random = SplitMix(0x4F_7065_6E41_7263u64.wrapping_add(texture_name(texture).len() as u64));
    match texture {
        CoreThemeTexture::Grain => (0..size * size).map(|_| random.unit() * 0.26).collect(),
        CoreThemeTexture::Sand => sand(size, &mut random),
        CoreThemeTexture::Denim => (0..size * size)
            .map(|index| {
                let x = (index % size) as f32;
                let y = (index / size) as f32;
                // Fine diagonal lines that repeat exactly across the tile's edge.
                let phase = (x + y) / size as f32 * 2. * std::f32::consts::PI * 25.;
                0.16 + 0.1 * phase.sin() + random.unit() * 0.03
            })
            .collect(),
        CoreThemeTexture::Tweed => tweed(size, &mut random),
    }
}

/// Straight RGBA. A small highlight on raised fibers keeps the pattern visible on dark material.
#[uniffi::export(name = "core_space_theme_texture_tile")]
pub fn texture_tile(texture: CoreThemeTexture) -> Bytes {
    let size = (TEXTURE_TILE_POINTS * 2) as usize;
    let values = texture_darkness(texture);
    let mut random = SplitMix(0x67_7261_696E);
    let mut bytes = vec![0u8; size * size * 4];
    for (index, value) in values.iter().enumerate() {
        let offset = index * 4;
        let (relief, highlight) = match texture {
            CoreThemeTexture::Grain => (value - 0.13, 130.),
            CoreThemeTexture::Sand => (value - 0.34, 200.),
            CoreThemeTexture::Denim => (value - 0.175, 160.),
            CoreThemeTexture::Tweed => (value - 0.31, 200.),
        };
        let alpha = (relief.abs() * 2.).min(1.);
        if relief < 0. {
            for channel in &mut bytes[offset..offset + 3] {
                let tint = if texture == CoreThemeTexture::Grain { random.unit() * 52. } else { 0. };
                *channel = (highlight + tint) as u8;
            }
        }
        bytes[offset + 3] = (alpha * 255.) as u8;
    }
    bytes.into()
}

/// Pebbles: bright stones with dark gaps, by distance to the nearest two points.
fn sand(size: usize, random: &mut SplitMix) -> Vec<f32> {
    let cells = 26i32;
    let cell = size as f32 / cells as f32;
    let points: Vec<[f32; 2]> = (0..cells * cells).map(|_| [random.unit(), random.unit()]).collect();
    let mut values = vec![0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 / cell;
            let py = y as f32 / cell;
            let (mut nearest, mut second) = (f32::MAX, f32::MAX);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let cx = px as i32 + dx;
                    let cy = py as i32 + dy;
                    let wrapped = (((cy + cells) % cells) * cells + ((cx + cells) % cells)) as usize;
                    let point = [points[wrapped][0] + cx as f32, points[wrapped][1] + cy as f32];
                    let distance = ((point[0] - px).powi(2) + (point[1] - py).powi(2)).sqrt();
                    if distance < nearest {
                        second = nearest;
                        nearest = distance;
                    } else if distance < second {
                        second = distance;
                    }
                }
            }
            let edge = ((second - nearest) * 5.).clamp(0., 1.);
            values[y * size + x] = 0.95 - 0.8 * edge;
        }
    }
    values
}

/// Soft gray cloud with fine fiber, wrapped so the tile repeats without a seam.
fn tweed(size: usize, random: &mut SplitMix) -> Vec<f32> {
    let lattice = 12i32;
    let heights: Vec<f32> = (0..lattice * lattice).map(|_| random.unit()).collect();
    let height = |x: i32, y: i32| heights[(((y + lattice) % lattice) * lattice + (x + lattice) % lattice) as usize];
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let mut values = vec![0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 / size as f32 * lattice as f32;
            let fy = y as f32 / size as f32 * lattice as f32;
            let (ix, iy) = (fx as i32, fy as i32);
            let tx = smooth(fx - ix as f32);
            let ty = smooth(fy - iy as f32);
            let top = height(ix, iy) + (height(ix + 1, iy) - height(ix, iy)) * tx;
            let bottom = height(ix, iy + 1) + (height(ix + 1, iy + 1) - height(ix, iy + 1)) * tx;
            let cloud = top + (bottom - top) * ty;
            values[y * size + x] = 0.2 + cloud * 0.14 + random.unit() * 0.08;
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::sidebar::CoreThemeColor;
    use crate::space_theme::{CoreThemeMode, CoreThemeWheel};

    fn theme(colors: Vec<CoreThemeColor>) -> CoreSpaceTheme {
        CoreSpaceTheme {
            colors,
            wheel: CoreThemeWheel::Analogous,
            lightness_at_center: 0.5,
            saturation: 0.5,
            intensity: 0.5,
            noise: 0.,
            texture: CoreThemeTexture::Grain,
            mode: CoreThemeMode::Automatic,
            light_backdrop: false,
            pad_position: None,
        }
    }

    #[test]
    fn sidebar_contrast_tracks_opacity_backing_and_appearance() {
        use crate::space_theme::{color, luminance};
        let mut gold = theme(vec![color(0.64, 0.57, 0.29)]);
        gold.intensity = 0.;
        assert!(crate::space_theme::palette(gold.colors[0].clone()).is_light_content);
        let dark = chrome_palette(&gold, true).unwrap();
        assert!(!dark.is_light_content && luminance(dark.title) > 0.65);
        assert!(chrome_palette(&gold, false).unwrap().is_light_content);
        gold.mode = CoreThemeMode::Light;
        assert!(chrome_palette(&gold, true).unwrap().is_light_content);
        gold.mode = CoreThemeMode::Dark;
        assert!(!chrome_palette(&gold, true).unwrap().is_light_content);
        gold.light_backdrop = true;
        assert!(chrome_palette(&gold, true).unwrap().is_light_content);
        assert!(chrome_palette(&theme(vec![]), false).is_none());
        for step in 0..=20 {
            let mut plain = theme(vec![color(1., 1., 1.)]);
            plain.intensity = f64::from(step) / 20.;
            let ink = luminance(chrome_palette(&plain, true).unwrap().title);
            let surface = crate::space_theme::linear(f64::from(coverage(&plain)));
            assert!((ink.max(surface) + 0.05) / (ink.min(surface) + 0.05) >= 4.5);
        }
    }

    fn pixel(pixels: &CoreThemePixels, x: u32, y: u32) -> [f32; 4] {
        let start = ((y * pixels.width + x) * 16) as usize;
        let mut out = [0f32; 4];
        for (channel, value) in out.iter_mut().enumerate() {
            let bytes = &pixels.values[start + channel * 4..start + channel * 4 + 4];
            *value = f32::from_le_bytes(bytes.try_into().unwrap());
        }
        out
    }

    #[test]
    fn a_window_shape_sets_the_height_and_no_colors_draw_nothing() {
        let blue = CoreThemeColor { red: 0.23, green: 0.44, blue: 0.85 };
        let pixels = pixels(theme(vec![blue]), 1.6, true, 128).unwrap();
        assert_eq!((pixels.width, pixels.height), (128, 80));
        assert_eq!(pixels.values.len(), 128 * 80 * 16);
        assert!(super::pixels(theme(vec![]), 1.6, true, 128).is_none());
    }

    #[test]
    fn one_color_covers_evenly_over_a_dark_backing() {
        let blue = CoreThemeColor { red: 0.23, green: 0.44, blue: 0.85 };
        let pixels = pixels(theme(vec![blue]), 1.6, true, 64).unwrap();
        let (corner, middle) = (pixel(&pixels, 0, 0), pixel(&pixels, 32, 20));
        for channel in 0..4 {
            assert!((corner[channel] - middle[channel]).abs() < 1e-5);
        }
        // Coverage 0.475 for intensity 0.5, backed by black at 0.166.
        assert!((corner[3] - (0.475 + 0.16625 * 0.525)).abs() < 1e-4);
        assert!(corner[2] > corner[0]);
    }

    #[test]
    fn a_weaker_black_theme_shows_the_blur_and_a_pale_one_keeps_its_light_surface() {
        use crate::space_theme::color;
        // How much of what lies behind the window shows, at its top and its bottom.
        let shows = |key: CoreThemeColor, intensity: f64| {
            let mut theme = theme(vec![key.clone(), key.clone(), key]);
            theme.light_backdrop = true;
            theme.intensity = intensity;
            let pixels = pixels(theme, 1.6, true, 64).unwrap();
            [1. - pixel(&pixels, 0, 0)[3], 1. - pixel(&pixels, 0, pixels.height - 1)[3]]
        };
        let black = |intensity| shows(color(0., 0., 0.), intensity);
        assert!(black(1.)[0] < 0.05 && black(1.)[1] < 0.02);
        assert!(black(0.5)[0] > 0.3);
        assert!(black(0.2)[0] > 0.55 && black(0.2)[1] > 0.35);
        for step in 0..10 {
            let (weaker, stronger) = (black(f64::from(step) / 10.), black(f64::from(step + 1) / 10.));
            assert!(weaker[0] > stronger[0] && weaker[1] > stronger[1]);
        }
        assert!(shows(color(0.64, 0.57, 0.29), 0.2)[0] < 0.18);
    }

    #[test]
    fn textures_repeat_the_same_on_every_call() {
        for texture in
            [CoreThemeTexture::Grain, CoreThemeTexture::Sand, CoreThemeTexture::Denim, CoreThemeTexture::Tweed]
        {
            let tile = texture_tile(texture);
            assert_eq!(tile.len(), 200 * 200 * 4);
            assert_eq!(tile, texture_tile(texture));
        }
        // The same first values the AppKit interface's generator gave.
        let grain = texture_darkness(CoreThemeTexture::Grain);
        let mut random = SplitMix(0x4F_7065_6E41_7263 + 5);
        assert_eq!(grain[0], random.unit() * 0.26);
    }
}

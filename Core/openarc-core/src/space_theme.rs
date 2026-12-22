//! A Space's look: up to three colors, how strongly they cover the window, a paper texture and a backing. The
//! color math (Display P3 HSL, Oklab, relative luminance), the wheel that derives the other colors from the key
//! one, the palette of text and fills, the page script that hands the colors to pages, the presets and the JSON
//! stored beside the Space. The platform draws.

use serde_json::Value;

use crate::import::sidebar::CoreThemeColor;
use crate::sync::json::{self as wire, Format, Json, Keyed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThemeWheel {
    Complementary,
    Analogous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThemeTexture {
    Grain,
    Sand,
    Denim,
    Tweed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThemeMode {
    Automatic,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSpaceTheme {
    /// The key color first. Extended sRGB, so saturated Display P3 colors survive.
    pub colors: Vec<CoreThemeColor>,
    pub wheel: CoreThemeWheel,
    /// Lightness at the editor pad's center; it moves with the chosen preset.
    pub lightness_at_center: f64,
    pub saturation: f64,
    pub intensity: f64,
    pub noise: f64,
    pub texture: CoreThemeTexture,
    pub mode: CoreThemeMode,
    /// A light translucent layer below the colors, independent of the window's blur setting.
    pub light_backdrop: bool,
    /// A neutral or clipped color alone cannot recover the position on the pad.
    pub pad_position: Option<CoreThemePadPoint>,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreThemePadPoint {
    pub x: f64,
    pub y: f64,
}

/// Display P3 HSL: hue in degrees, saturation and lightness in 0...1.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreThemeHsl {
    pub hue: f64,
    pub saturation: f64,
    pub lightness: f64,
}

/// Colors of the theme's text and fills on its background.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreThemePalette {
    pub is_light_content: bool,
    pub tinted_light: CoreThemeColor,
    pub shaded_dark: CoreThemeColor,
    pub title: CoreThemeColor,
    /// The editor's card.
    pub card: CoreThemeColor,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCssVariable {
    pub name: String,
    pub value: String,
}

/// An editor swatch: a key color and how many colors the wheel derives from it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreThemeSwatch {
    pub key: CoreThemeColor,
    pub color_count: u32,
    pub wheel: CoreThemeWheel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThemeHueName {
    White,
    Black,
    Gray,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Red,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThemeShade {
    Plain,
    Light,
    Dark,
}

/// A color's plain name, for a screen reader: a hue or white, black and gray, and how light it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreThemeColorName {
    pub hue: CoreThemeHueName,
    pub shade: CoreThemeShade,
}

pub const MAXIMUM_COLORS: usize = 3;
/// How much lightness one point of distance from the editor pad's center adds.
pub const LIGHTNESS_PER_POINT: f64 = 0.00296;
/// Where a preset's key color sits on the pad, away from the center.
pub const PRESET_KNOB_RADIUS: f64 = 84.0;

fn color(red: f64, green: f64, blue: f64) -> CoreThemeColor {
    CoreThemeColor { red, green, blue }
}

// MARK: - Color math

fn linear(value: f64) -> f64 {
    let magnitude = value.abs();
    let result = if magnitude <= 0.04045 { magnitude / 12.92 } else { ((magnitude + 0.055) / 1.055).powf(2.4) };
    if value < 0.0 { -result } else { result }
}

fn encoded(value: f64) -> f64 {
    let magnitude = value.abs();
    let result = if magnitude <= 0.003_130_8 { magnitude * 12.92 } else { 1.055 * magnitude.powf(1.0 / 2.4) - 0.055 };
    if value < 0.0 { -result } else { result }
}

fn cube_root(value: f64) -> f64 {
    if value < 0.0 { -(-value).powf(1.0 / 3.0) } else { value.powf(1.0 / 3.0) }
}

fn display_p3(color: &CoreThemeColor) -> (f64, f64, f64) {
    let (r, g, b) = (linear(color.red), linear(color.green), linear(color.blue));
    (
        encoded(0.822_462_1 * r + 0.177_538 * g),
        encoded(0.033_194_1 * r + 0.966_805_8 * g),
        encoded(0.017_082_7 * r + 0.072_397_4 * g + 0.910_519_9 * b),
    )
}

fn from_display_p3(red: f64, green: f64, blue: f64) -> CoreThemeColor {
    let (r, g, b) = (linear(red), linear(green), linear(blue));
    color(
        encoded(1.224_940_1 * r - 0.224_940_4 * g),
        encoded(-0.042_056_9 * r + 1.042_057_1 * g),
        encoded(-0.019_637_6 * r - 0.078_636_1 * g + 1.098_273_5 * b),
    )
}

#[uniffi::export(name = "core_theme_color_hsl")]
pub fn hsl(color: CoreThemeColor) -> CoreThemeHsl {
    let (r, g, b) = display_p3(&color);
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let chroma = high - low;
    let lightness = (high + low) / 2.0;
    if chroma.partial_cmp(&0.00001) != Some(std::cmp::Ordering::Greater) {
        return CoreThemeHsl { hue: 0.0, saturation: 0.0, lightness };
    }
    let hue = if high == r {
        ((g - b) / chroma + if g < b { 6.0 } else { 0.0 }) * 60.0
    } else if high == g {
        ((b - r) / chroma + 2.0) * 60.0
    } else {
        ((r - g) / chroma + 4.0) * 60.0
    };
    CoreThemeHsl { hue, saturation: chroma / (1.0 - (2.0 * lightness - 1.0).abs()).max(0.00001), lightness }
}

/// The color of this Display P3 hue, saturation and lightness.
#[uniffi::export(name = "core_theme_color_from_hsl")]
pub fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> CoreThemeColor {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = ((hue % 360.0) + 360.0) % 360.0 / 60.0;
    let x = chroma * (1.0 - ((sector % 2.0) - 1.0).abs());
    #[allow(clippy::cast_possible_truncation)]
    let (r, g, b) = match sector as i64 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    from_display_p3(r + m, g + m, b + m)
}

/// Relative luminance, which decides between dark and light content.
#[uniffi::export(name = "core_theme_color_luminance")]
pub fn luminance(color: CoreThemeColor) -> f64 {
    0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
}

/// The color in Oklab, for blending gradients.
#[uniffi::export(name = "core_theme_color_oklab")]
#[allow(clippy::cast_possible_truncation)]
pub fn oklab(color: CoreThemeColor) -> Vec<f32> {
    let (r, g, b) = (linear(color.red), linear(color.green), linear(color.blue));
    let l = cube_root(0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b);
    let m = cube_root(0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b);
    let s = cube_root(0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b);
    vec![
        (0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s) as f32,
        (1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s) as f32,
        (0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s) as f32,
    ]
}

fn mixed_with_white(color: &CoreThemeColor, amount: f64) -> CoreThemeColor {
    CoreThemeColor {
        red: color.red + (1.0 - color.red) * amount,
        green: color.green + (1.0 - color.green) * amount,
        blue: color.blue + (1.0 - color.blue) * amount,
    }
}

fn scaled(color: &CoreThemeColor, amount: f64) -> CoreThemeColor {
    CoreThemeColor { red: color.red * amount, green: color.green * amount, blue: color.blue * amount }
}

fn with_lightness(color: &CoreThemeColor, lightness: f64) -> CoreThemeColor {
    let hsl = hsl(color.clone());
    from_hsl(hsl.hue, hsl.saturation, lightness)
}

/// `Double.description`, as string interpolation writes a `Double`.
fn swift_description(value: f64) -> String {
    match wire::number(value) {
        Ok(text) if text.contains(['.', 'e']) => text,
        Ok(text) => text + ".0",
        Err(_) if value.is_nan() => "nan".to_owned(),
        Err(_) => if value < 0.0 { "-inf" } else { "inf" }.to_owned(),
    }
}

/// A CSS `rgba()` of the color, its channels clamped and rounded to 0...255.
#[uniffi::export(name = "core_theme_color_css")]
pub fn css_value(color: CoreThemeColor, alpha: f64) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as i64;
    format!(
        "rgba({}, {}, {}, {})",
        channel(color.red),
        channel(color.green),
        channel(color.blue),
        swift_description(alpha)
    )
}

#[uniffi::export(name = "core_theme_color_name")]
pub fn color_name(color: CoreThemeColor) -> CoreThemeColorName {
    let CoreThemeHsl { hue, saturation, lightness } = hsl(color);
    if saturation < 0.12 || lightness > 0.97 || lightness < 0.06 {
        let hue = if lightness > 0.9 {
            CoreThemeHueName::White
        } else if lightness < 0.12 {
            CoreThemeHueName::Black
        } else {
            CoreThemeHueName::Gray
        };
        return CoreThemeColorName { hue, shade: CoreThemeShade::Plain };
    }
    let hue = match hue {
        hue if (15.0..40.0).contains(&hue) => CoreThemeHueName::Orange,
        hue if (40.0..65.0).contains(&hue) => CoreThemeHueName::Yellow,
        hue if (65.0..150.0).contains(&hue) => CoreThemeHueName::Green,
        hue if (150.0..190.0).contains(&hue) => CoreThemeHueName::Teal,
        hue if (190.0..255.0).contains(&hue) => CoreThemeHueName::Blue,
        hue if (255.0..290.0).contains(&hue) => CoreThemeHueName::Purple,
        hue if (290.0..345.0).contains(&hue) => CoreThemeHueName::Pink,
        _ => CoreThemeHueName::Red,
    };
    let shade = if lightness > 0.8 {
        CoreThemeShade::Light
    } else if lightness < 0.3 {
        CoreThemeShade::Dark
    } else {
        CoreThemeShade::Plain
    };
    CoreThemeColorName { hue, shade }
}

// MARK: - Themes

/// Other colors for a key color: the far side of the wheel, or its neighbors.
#[uniffi::export(name = "core_space_theme_colors")]
pub fn colors(key: CoreThemeColor, count: i64, wheel: CoreThemeWheel) -> Vec<CoreThemeColor> {
    let offsets = wheel_offsets(wheel, count);
    let CoreThemeHsl { hue, saturation, lightness } = hsl(key.clone());
    std::iter::once(key).chain(offsets.iter().map(|offset| from_hsl(hue + offset, saturation, lightness))).collect()
}

fn wheel_offsets(wheel: CoreThemeWheel, count: i64) -> &'static [f64] {
    match (wheel, count) {
        (CoreThemeWheel::Complementary, 2) => &[180.0],
        (CoreThemeWheel::Complementary, 3..) => &[150.0, 210.0],
        (CoreThemeWheel::Analogous, 2) => &[40.0],
        (CoreThemeWheel::Analogous, 3..) => &[40.0, -40.0],
        _ => &[],
    }
}

/// A chosen preset: its key color at its usual place on the editor pad.
#[uniffi::export(name = "core_space_theme_preset")]
pub fn preset(key: CoreThemeColor, color_count: i64, wheel: CoreThemeWheel) -> CoreSpaceTheme {
    let CoreThemeHsl { saturation, lightness, .. } = hsl(key.clone());
    CoreSpaceTheme {
        colors: colors(key, color_count, wheel),
        wheel,
        lightness_at_center: (lightness - PRESET_KNOB_RADIUS * LIGHTNESS_PER_POINT).min(0.5),
        saturation,
        intensity: 1.0,
        noise: 0.0,
        texture: CoreThemeTexture::Grain,
        mode: CoreThemeMode::Automatic,
        light_backdrop: false,
        pad_position: None,
    }
}

/// The soft gradients a new Space takes when nobody picked a theme for it, in turn: two neighboring pastel hues,
/// lavender into pink first.
const FALLBACK_HUES: [f64; 8] = [250.0, 320.0, 200.0, 155.0, 35.0, 280.0, 10.0, 95.0];

/// The theme of the `index`th new Space nobody chose one for (counting from 0, rotating through eight pastel
/// gradients), instead of the plain gray of no theme.
#[uniffi::export(name = "core_space_theme_fallback")]
pub fn fallback(index: i64) -> CoreSpaceTheme {
    let hue = FALLBACK_HUES[index.rem_euclid(FALLBACK_HUES.len() as i64) as usize];
    preset(from_hsl(hue, 0.6, 0.86), 2, CoreThemeWheel::Analogous)
}

/// A theme another browser keeps: the preset for its first color, with the colors, wheel, intensity, noise and
/// texture it sets. `None` without a color.
#[uniffi::export(name = "core_space_theme_imported")]
pub fn imported(theme: crate::import::sidebar::CoreImportedTheme) -> Option<CoreSpaceTheme> {
    let key = theme.colors.first()?.clone();
    let mut result = preset(key, 1, CoreThemeWheel::Complementary);
    result.colors = theme.colors;
    result.light_backdrop = theme.light_backdrop;
    if let Some(mode) = theme.mode {
        result.mode = mode;
    }
    if theme.analogous {
        result.wheel = CoreThemeWheel::Analogous;
    }
    if let Some(intensity) = theme.intensity {
        result.intensity = intensity;
    }
    if let Some(noise) = theme.noise {
        result.noise = noise;
    }
    if let Some(texture) = theme.texture {
        result.texture = texture_named(&texture).unwrap_or(CoreThemeTexture::Grain);
    }
    Some(result)
}

/// Moves all colors together so the key color sits `dx`, `dy` points from the editor pad's center.
#[uniffi::export(name = "core_space_theme_moving_key")]
pub fn moving_key(mut theme: CoreSpaceTheme, dx: f64, dy: f64) -> CoreSpaceTheme {
    theme.pad_position = None;
    let hue = dy.atan2(dx) * 180.0 / std::f64::consts::PI;
    let lightness = (theme.lightness_at_center + dx.hypot(dy) * LIGHTNESS_PER_POINT).clamp(0.0, 1.0);
    let key = from_hsl(hue, theme.saturation, lightness);
    theme.colors = colors(key, theme.colors.len().max(1) as i64, theme.wheel);
    theme
}

#[uniffi::export(name = "core_space_theme_adding_color")]
pub fn adding_color(mut theme: CoreSpaceTheme) -> CoreSpaceTheme {
    if let Some(key) = theme.colors.first().cloned()
        && theme.colors.len() < MAXIMUM_COLORS
    {
        theme.colors = colors(key, theme.colors.len() as i64 + 1, theme.wheel);
    }
    theme
}

/// The last color goes too, which leaves the Space without a theme color.
#[uniffi::export(name = "core_space_theme_removing_color")]
pub fn removing_color(mut theme: CoreSpaceTheme) -> CoreSpaceTheme {
    if let Some(key) = theme.colors.first().cloned() {
        theme.colors =
            if theme.colors.len() == 1 { Vec::new() } else { colors(key, theme.colors.len() as i64 - 1, theme.wheel) };
    }
    if theme.colors.is_empty() {
        theme.pad_position = None;
    }
    theme
}

#[uniffi::export(name = "core_space_theme_palette")]
pub fn palette(key: CoreThemeColor) -> CoreThemePalette {
    let is_light_content = luminance(key.clone()) > 0.179;
    let tinted_light = with_lightness(&key, 0.94);
    let shaded_dark = with_lightness(&key, hsl(key.clone()).lightness / 2.0);
    let title = if is_light_content { scaled(&shaded_dark, 0.3) } else { mixed_with_white(&shaded_dark, 0.85) };
    let card = mixed_with_white(&scaled(&shaded_dark, 0.3), 0.15);
    CoreThemePalette { is_light_content, tinted_light, shaded_dark, title, card }
}

/// The theme as CSS variables, for pages that adapt to the Space's colors.
#[uniffi::export(name = "core_space_theme_css_variables")]
pub fn css_variables(key: CoreThemeColor) -> Vec<CoreCssVariable> {
    let CoreThemePalette { is_light_content, tinted_light, shaded_dark, title, .. } = palette(key.clone());
    let dark = !is_light_content;
    let pick = |when_dark: CoreThemeColor, when_light: CoreThemeColor| if dark { when_dark } else { when_light };
    let entries: [(&str, CoreThemeColor, f64); 12] = [
        ("title", title, 1.0),
        ("subtitle", pick(mixed_with_white(&shaded_dark, 0.47), mixed_with_white(&shaded_dark, 0.6)), 1.0),
        ("background", pick(scaled(&shaded_dark, 0.3), mixed_with_white(&shaded_dark, 0.9)), 1.0),
        ("backgroundExtra", pick(scaled(&shaded_dark, 0.15), mixed_with_white(&shaded_dark, 0.99)), 1.0),
        ("cutoutColor", pick(shaded_dark.clone(), tinted_light.clone()), 1.0),
        (
            "focus",
            pick(mixed_with_white(&shaded_dark, 0.195), mixed_with_white(&shaded_dark, 0.5)),
            if dark { 0.8075 } else { 1.0 },
        ),
        (
            "hover",
            pick(mixed_with_white(&shaded_dark, 0.27), mixed_with_white(&shaded_dark, 0.8)),
            if dark { 0.48 } else { 1.0 },
        ),
        ("foregroundPrimary", pick(tinted_light.clone(), key.clone()), 1.0),
        ("foregroundSecondary", key.clone(), 1.0),
        ("foregroundTertiary", pick(key.clone(), tinted_light.clone()), 1.0),
        ("maxContrastColor", pick(tinted_light.clone(), shaded_dark.clone()), 1.0),
        ("minContrastColor", pick(shaded_dark, tinted_light), 1.0),
    ];
    entries
        .into_iter()
        .map(|(name, color, alpha)| CoreCssVariable {
            name: format!("--arc-palette-{name}"),
            value: css_value(color, alpha),
        })
        .collect()
}

/// Sets the theme's variables on each new page; `None` without a theme color.
#[uniffi::export(name = "core_space_theme_page_script")]
pub fn page_script(theme: CoreSpaceTheme) -> Option<String> {
    let key = theme.colors.first()?.clone();
    let mut variables: Vec<(String, String)> =
        css_variables(key.clone()).into_iter().map(|variable| (variable.name, variable.value)).collect();
    variables.push(("--arc-background-simple-color".to_owned(), css_value(key, 1.0)));
    if theme.colors.len() > 1 {
        variables.push(("--arc-background-gradient-color0".to_owned(), css_value(theme.colors[0].clone(), 1.0)));
        variables.push(("--arc-background-gradient-color1".to_owned(), css_value(theme.colors[1].clone(), 1.0)));
    }
    if theme.colors.len() > 2 {
        variables.push(("--arc-background-gradient-overlay-color0".to_owned(), "rgba(0, 0, 0, 0)".to_owned()));
        variables
            .push(("--arc-background-gradient-overlay-color1".to_owned(), css_value(theme.colors[2].clone(), 1.0)));
    }
    let calls: String = variables.iter().map(|(name, value)| format!("s.setProperty('{name}','{value}');")).collect();
    Some(format!(
        "(function(){{function a(){{var s=document.documentElement.style;{calls}}}if(document.documentElement){{a();}}else{{document.addEventListener('readystatechange',a,{{once:true}});}}}})();"
    ))
}

// MARK: - Storage

fn wheel_name(wheel: CoreThemeWheel) -> &'static str {
    match wheel {
        CoreThemeWheel::Complementary => "complementary",
        CoreThemeWheel::Analogous => "analogous",
    }
}

fn texture_named(name: &str) -> Option<CoreThemeTexture> {
    [CoreThemeTexture::Grain, CoreThemeTexture::Sand, CoreThemeTexture::Denim, CoreThemeTexture::Tweed]
        .into_iter()
        .find(|texture| texture_name(*texture) == name)
}

fn texture_name(texture: CoreThemeTexture) -> &'static str {
    match texture {
        CoreThemeTexture::Grain => "grain",
        CoreThemeTexture::Sand => "sand",
        CoreThemeTexture::Denim => "denim",
        CoreThemeTexture::Tweed => "tweed",
    }
}

fn mode_name(mode: CoreThemeMode) -> &'static str {
    match mode {
        CoreThemeMode::Automatic => "automatic",
        CoreThemeMode::Light => "light",
        CoreThemeMode::Dark => "dark",
    }
}

/// The theme as it is stored beside the Space: `JSONEncoder` with sorted keys. `None` for a number JSON cannot
/// hold.
#[uniffi::export(name = "core_space_theme_stored")]
pub fn stored(theme: CoreSpaceTheme) -> Option<String> {
    let colors = theme
        .colors
        .iter()
        .map(|color| {
            Json::Object(vec![
                ("red".to_owned(), Json::Double(color.red)),
                ("green".to_owned(), Json::Double(color.green)),
                ("blue".to_owned(), Json::Double(color.blue)),
            ])
        })
        .collect();
    let mut fields = vec![
        ("colors".to_owned(), Json::Array(colors)),
        ("wheel".to_owned(), Json::String(wheel_name(theme.wheel).to_owned())),
        ("lightnessAtCenter".to_owned(), Json::Double(theme.lightness_at_center)),
        ("saturation".to_owned(), Json::Double(theme.saturation)),
        ("intensity".to_owned(), Json::Double(theme.intensity)),
        ("noise".to_owned(), Json::Double(theme.noise)),
        ("texture".to_owned(), Json::String(texture_name(theme.texture).to_owned())),
        ("mode".to_owned(), Json::String(mode_name(theme.mode).to_owned())),
    ];
    if let Some(position) = theme.pad_position {
        fields.push((
            "padPosition".to_owned(),
            Json::Object(vec![("x".to_owned(), Json::Double(position.x)), ("y".to_owned(), Json::Double(position.y))]),
        ));
    }
    if theme.light_backdrop {
        fields.push(("lightBackdrop".to_owned(), Json::Bool(true)));
    }
    Json::Object(fields).write(Format::SORTED).ok().and_then(|bytes| String::from_utf8(bytes).ok())
}

fn decode_named<T: Copy>(value: &Value, names: &[(&str, T)]) -> wire::Decoded<T> {
    let name = wire::string(value)?;
    names.iter().find(|(known, _)| *known == name).map(|(_, value)| *value).ok_or(wire::DecodeError(name))
}

fn decode(text: &str) -> wire::Decoded<CoreSpaceTheme> {
    let value = crate::foundation_json::parse(text.as_bytes(), true).ok_or_else(|| wire::DecodeError("json".into()))?;
    let theme = Keyed::of(&value)?;
    let colors = theme.decode("colors", |value| {
        wire::array(value, |value| {
            let color = Keyed::of(value)?;
            Ok(CoreThemeColor {
                red: color.decode("red", wire::double)?,
                green: color.decode("green", wire::double)?,
                blue: color.decode("blue", wire::double)?,
            })
        })
    })?;
    Ok(CoreSpaceTheme {
        colors,
        wheel: theme.decode("wheel", |value| {
            decode_named(
                value,
                &[("complementary", CoreThemeWheel::Complementary), ("analogous", CoreThemeWheel::Analogous)],
            )
        })?,
        lightness_at_center: theme.decode("lightnessAtCenter", wire::double)?,
        saturation: theme.decode("saturation", wire::double)?,
        intensity: theme.decode("intensity", wire::double)?,
        noise: theme.decode("noise", wire::double)?,
        texture: theme.decode("texture", |value| {
            decode_named(
                value,
                &[
                    ("grain", CoreThemeTexture::Grain),
                    ("sand", CoreThemeTexture::Sand),
                    ("denim", CoreThemeTexture::Denim),
                    ("tweed", CoreThemeTexture::Tweed),
                ],
            )
        })?,
        pad_position: theme.decode_if_present("padPosition", |value| {
            let position = Keyed::of(value)?;
            Ok(CoreThemePadPoint { x: position.decode("x", wire::double)?, y: position.decode("y", wire::double)? })
        })?,
        light_backdrop: theme.decode_if_present("lightBackdrop", wire::boolean)?.unwrap_or(false),
        mode: theme.decode("mode", |value| {
            decode_named(
                value,
                &[
                    ("automatic", CoreThemeMode::Automatic),
                    ("light", CoreThemeMode::Light),
                    ("dark", CoreThemeMode::Dark),
                ],
            )
        })?,
    })
}

/// Color names older versions stored in place of a theme.
const LEGACY_COLORS: [(&str, [f64; 3]); 9] = [
    ("blue", [0.424, 0.729, 0.851]),
    ("purple", [0.651, 0.447, 0.616]),
    ("pink", [0.95, 0.608, 0.733]),
    ("red", [0.949, 0.369, 0.42]),
    ("orange", [1.0, 0.522, 0.344]),
    ("yellow", [0.973, 0.835, 0.346]),
    ("green", [0.204, 0.91, 0.584]),
    ("teal", [0.133, 0.381, 0.288]),
    ("gray", [0.5, 0.5, 0.5]),
];

/// The theme in storage: its JSON, or a color name older versions stored.
#[uniffi::export(name = "core_space_theme_from_stored")]
pub fn from_stored(stored: String) -> Option<CoreSpaceTheme> {
    if let Ok(theme) = decode(&stored) {
        return Some(theme);
    }
    let (_, [red, green, blue]) = LEGACY_COLORS.iter().find(|(name, _)| *name == stored)?;
    Some(preset(color(*red, *green, *blue), 1, CoreThemeWheel::Complementary))
}

/// The editor's swatches, five pages of nine.
#[uniffi::export(name = "core_space_theme_presets")]
pub fn presets() -> Vec<Vec<CoreThemeSwatch>> {
    let single = [
        [0.95, 0.918, 0.894],
        [0.95, 0.608, 0.733],
        [0.651, 0.447, 0.616],
        [0.949, 0.369, 0.42],
        [1.0, 0.522, 0.344],
        [0.973, 0.835, 0.346],
        [0.204, 0.91, 0.584],
        [0.424, 0.729, 0.851],
        [0.4, 0.404, 0.537],
    ];
    let pastel = [
        [0.996, 0.984, 0.981],
        [0.999, 0.914, 0.953],
        [0.944, 0.82, 0.925],
        [1.0, 0.796, 0.82],
        [1.0, 0.878, 0.827],
        [1.0, 0.976, 0.898],
        [0.871, 0.992, 0.922],
        [0.863, 0.953, 0.988],
        [0.774, 0.776, 0.898],
    ];
    let drab = [
        [0.306, 0.228, 0.353],
        [0.411, 0.21, 0.343],
        [0.561, 0.249, 0.259],
        [0.692, 0.427, 0.25],
        [0.843, 0.701, 0.366],
        [0.805, 0.8, 0.643],
        [0.479, 0.664, 0.509],
        [0.133, 0.381, 0.288],
        [0.147, 0.27, 0.42],
    ];
    let grey = [1.0, 0.9, 0.8, 0.7, 0.5, 0.4, 0.2, 0.1, 0.0].map(|value| [value, value, value]);
    let page = |colors: &[[f64; 3]], color_count: u32, wheel: CoreThemeWheel| -> Vec<CoreThemeSwatch> {
        colors.iter().map(|[r, g, b]| CoreThemeSwatch { key: color(*r, *g, *b), color_count, wheel }).collect()
    };
    vec![
        page(&single, 1, CoreThemeWheel::Complementary),
        page(&single, 3, CoreThemeWheel::Analogous),
        page(&pastel, 1, CoreThemeWheel::Complementary),
        page(&drab, 1, CoreThemeWheel::Complementary),
        page(&grey, 1, CoreThemeWheel::Complementary),
    ]
}

pub mod editor;
pub use editor::*;

pub mod render;
pub use render::{CoreThemePixels, TEXTURE_TILE_POINTS, chrome_palette, pixels, texture_darkness, texture_tile};

#[cfg(test)]
mod fixture_tests;

#[cfg(test)]
mod imported_tests {
    use super::*;
    use crate::import::sidebar::CoreImportedTheme;

    #[test]
    fn an_imported_theme_keeps_what_its_browser_sets_over_the_preset() {
        let red = CoreThemeColor { red: 1.0, green: 0.0, blue: 0.0 };
        let blue = CoreThemeColor { red: 0.0, green: 0.0, blue: 1.0 };
        let theme = imported(CoreImportedTheme {
            colors: vec![red.clone(), blue.clone()],
            analogous: true,
            light_backdrop: false,
            mode: None,
            intensity: Some(0.4),
            noise: None,
            texture: Some("denim".to_owned()),
        })
        .unwrap();
        let preset = preset(red.clone(), 1, CoreThemeWheel::Complementary);
        assert_eq!(theme.colors, vec![red, blue]);
        assert_eq!(theme.wheel, CoreThemeWheel::Analogous);
        assert_eq!(theme.intensity, 0.4);
        assert_eq!(theme.noise, preset.noise);
        assert_eq!(theme.lightness_at_center, preset.lightness_at_center);
        assert_eq!(theme.texture, CoreThemeTexture::Denim);
        let unknown = CoreImportedTheme {
            colors: vec![CoreThemeColor { red: 0.5, green: 0.5, blue: 0.5 }],
            analogous: false,
            light_backdrop: false,
            mode: None,
            intensity: None,
            noise: None,
            texture: Some("velvet".to_owned()),
        };
        assert_eq!(imported(unknown).unwrap().texture, CoreThemeTexture::Grain);
        assert!(
            imported(CoreImportedTheme {
                colors: vec![],
                analogous: false,
                light_backdrop: false,
                mode: None,
                intensity: None,
                noise: None,
                texture: None
            })
            .is_none()
        );
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn new_spaces_take_eight_soft_gradients_in_turn() {
        let themes: Vec<CoreSpaceTheme> = (0..8).map(fallback).collect();
        for theme in &themes {
            assert_eq!(theme.colors.len(), 2, "a gradient of two colors");
            assert_eq!(theme.wheel, CoreThemeWheel::Analogous);
            for color in &theme.colors {
                let CoreThemeHsl { lightness, .. } = hsl(color.clone());
                assert!(lightness > 0.8, "pastel, not {lightness}");
            }
            assert!(palette(theme.colors[0].clone()).is_light_content);
        }
        for (index, theme) in themes.iter().enumerate() {
            assert!(themes[index + 1..].iter().all(|other| other.colors != theme.colors), "eight different themes");
        }
        assert_eq!(fallback(8), fallback(0));
        assert_eq!(fallback(-1), fallback(7));
    }
}

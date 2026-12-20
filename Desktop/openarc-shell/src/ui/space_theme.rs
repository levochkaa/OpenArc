//! A Space's theme behind the window: the gradient and texture the Rust core draws for both interfaces
//! (`core_space_theme_pixels`, `core_space_theme_texture_tile`), and the palette the sidebar takes from it, as the
//! AppKit interface's `BrowserChromeBackgroundNSView` and `BrowserSidebarChromeView` apply them.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use gpui::{RenderImage, Rgba};
use image::{Frame, RgbaImage};
use openarc_core::{
    import::sidebar::CoreThemeColor,
    space_theme::{
        CoreSpaceTheme, CoreThemeMode, CoreThemeTexture, chrome_palette, from_stored, pixels, stored, texture_tile,
    },
    sync::model::CoreSpaceSnapshot,
};

use super::theme::Theme;

/// A texture tile's side in points (`TEXTURE_TILE_POINTS`); its pixels are twice that.
pub const TEXTURE_TILE: f32 = 100.;

/// The theme a Space carries, if any.
pub fn theme(space: &CoreSpaceSnapshot) -> Option<CoreSpaceTheme> {
    let theme = from_stored(space.color_name.clone()?)?;
    (!theme.colors.is_empty()).then_some(theme)
}

/// Whether the theme's colors are drawn dark: its own mode, or the window's.
pub fn draws_dark(theme: &CoreSpaceTheme, window_dark: bool) -> bool {
    match theme.mode {
        CoreThemeMode::Light => false,
        CoreThemeMode::Dark => true,
        CoreThemeMode::Automatic => window_dark,
    }
}

thread_local! {
    static PIXELS: RefCell<HashMap<(String, i32, bool), Arc<(Vec<f32>, u32, u32)>>> = RefCell::default();
    static GRADIENTS: RefCell<HashMap<(String, i32, bool), Arc<RenderImage>>> = RefCell::default();
    static TEXTURES: RefCell<HashMap<String, Arc<RenderImage>>> = RefCell::default();
}

/// GPUI takes straight BGRA; the core draws premultiplied extended sRGB, which an 8-bit image clamps.
pub(crate) fn to_image(width: u32, height: u32, rgba: impl Iterator<Item = [f32; 4]>) -> Arc<RenderImage> {
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for [red, green, blue, alpha] in rgba {
        let straight = |value: f32| if alpha > 0. { (value / alpha).clamp(0., 1.) } else { 0. };
        for value in [straight(blue), straight(green), straight(red), alpha.clamp(0., 1.)] {
            bytes.push((value * 255.).round() as u8);
        }
    }
    let image = RgbaImage::from_raw(width, height, bytes).expect("a buffer of the image's size");
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

fn drawn(theme: &CoreSpaceTheme, aspect: f32, dark: bool) -> Option<((String, i32, bool), Arc<(Vec<f32>, u32, u32)>)> {
    // Dragging can produce hundreds of distinct frames. Texture and the pointer
    // position do not affect the gradient, and only recent frames need caching.
    let mut gradient = theme.clone();
    gradient.noise = 0.;
    gradient.texture = CoreThemeTexture::Grain;
    gradient.pad_position = None;
    let stored = stored(gradient)?;
    // The AppKit interface draws again only once the window's shape changes noticeably.
    let key = (stored, (aspect * 20.).round() as i32, dark);
    if let Some(pixels) = PIXELS.with(|cache| cache.borrow().get(&key).cloned()) {
        return Some((key, pixels));
    }
    let pixels = pixels(theme.clone(), aspect as f64, dark, 128)?;
    let floats: Vec<f32> =
        pixels.values.chunks_exact(4).map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap_or_default())).collect();
    let drawn = Arc::new((floats, pixels.width, pixels.height));
    PIXELS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(key.clone(), drawn.clone());
    });
    Some((key, drawn))
}

/// The theme alone at `u`, `v` (0 to 1 across and down), its color and its own opacity, as it lies over a blurred
/// window background.
pub fn tint_at(theme: &CoreSpaceTheme, aspect: f32, dark: bool, u: f32, v: f32) -> Rgba {
    let Some((_, drawn)) = drawn(theme, aspect, dark) else { return Rgba { r: 0., g: 0., b: 0., a: 0. } };
    let (values, width, height) = &*drawn;
    let x = ((u * *width as f32) as u32).min(width - 1);
    let y = ((v * *height as f32) as u32).min(height - 1);
    let index = ((y * width + x) * 4) as usize;
    let [red, green, blue, alpha] = [values[index], values[index + 1], values[index + 2], values[index + 3]];
    let straight = |value: f32| if alpha > 0. { (value / alpha).clamp(0., 1.) } else { 0. };
    Rgba { r: straight(red), g: straight(green), b: straight(blue), a: alpha.clamp(0., 1.) }
}

/// `top` laid over `base`, either of them translucent: the color and opacity of the two together.
pub fn over(top: Rgba, base: Rgba) -> Rgba {
    let alpha = top.a + base.a * (1. - top.a);
    if alpha <= 0. {
        return Rgba { r: 0., g: 0., b: 0., a: 0. };
    }
    let channel = |top_value: f32, base_value: f32| (top_value * top.a + base_value * base.a * (1. - top.a)) / alpha;
    Rgba { r: channel(top.r, base.r), g: channel(top.g, base.g), b: channel(top.b, base.b), a: alpha }
}

#[test]
fn a_color_over_another_keeps_what_shows_of_each() {
    let clear = Rgba { r: 0., g: 0., b: 0., a: 0. };
    let red = Rgba { r: 1., g: 0., b: 0., a: 0.5 };
    let blue = Rgba { r: 0., g: 0., b: 1., a: 0.5 };
    assert_eq!(over(red, clear), red);
    assert_eq!(over(clear, blue), blue);
    assert_eq!(over(clear, clear), clear);
    let both = over(red, blue);
    assert!((both.a - 0.75).abs() < 1e-6);
    // Premultiplied, red gives 0.5 and blue 0.25 of the 0.75 that shows.
    assert!((both.r - 0.5 / 0.75).abs() < 1e-6 && (both.b - 0.25 / 0.75).abs() < 1e-6);
    let opaque = Rgba { r: 0.2, g: 0.4, b: 0.6, a: 1. };
    assert_eq!(over(opaque, blue), opaque);
}

/// The window's background at `u`, `v` (0 to 1 across and down): the theme over `base`.
pub fn color_at(theme: &CoreSpaceTheme, aspect: f32, dark: bool, u: f32, v: f32, base: Rgba) -> Rgba {
    let Some((_, drawn)) = drawn(theme, aspect, dark) else { return base };
    let (values, width, height) = &*drawn;
    let x = ((u * *width as f32) as u32).min(width - 1);
    let y = ((v * *height as f32) as u32).min(height - 1);
    let index = ((y * width + x) * 4) as usize;
    let [red, green, blue, alpha] = [values[index], values[index + 1], values[index + 2], values[index + 3]];
    // Premultiplied over the base.
    Rgba {
        r: (red + base.r * (1. - alpha)).clamp(0., 1.),
        g: (green + base.g * (1. - alpha)).clamp(0., 1.),
        b: (blue + base.b * (1. - alpha)).clamp(0., 1.),
        a: 1.,
    }
}

/// The theme's gradient for a window `aspect` times as wide as tall, and its size in texels without the border.
/// The image carries a border of one texel copied from its edge: stretched over the window, a scaled image's edge
/// texels blend with what lies past them, which would darken the window's edges. Draw it one texel past every edge
/// of the window ([`GRADIENT_BORDER`]), so the border falls outside.
pub fn gradient(theme: &CoreSpaceTheme, aspect: f32, dark: bool) -> Option<(Arc<RenderImage>, u32, u32)> {
    let (key, drawn) = drawn(theme, aspect, dark)?;
    let (floats, width, height) = &*drawn;
    let (width, height) = (*width, *height);
    if let Some(image) = GRADIENTS.with(|cache| cache.borrow().get(&key).cloned()) {
        return Some((image, width, height));
    }
    let texel = |x: i64, y: i64| {
        let x = x.clamp(0, width as i64 - 1) as u32;
        let y = y.clamp(0, height as i64 - 1) as u32;
        let index = ((y * width + x) * 4) as usize;
        [floats[index], floats[index + 1], floats[index + 2], floats[index + 3]]
    };
    let border = GRADIENT_BORDER as i64;
    let image = to_image(
        width + 2 * GRADIENT_BORDER,
        height + 2 * GRADIENT_BORDER,
        (0..(height as i64 + 2 * border))
            .flat_map(|y| (0..(width as i64 + 2 * border)).map(move |x| (x - border, y - border)))
            .map(|(x, y)| texel(x, y)),
    );
    GRADIENTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(key, image.clone());
    });
    Some((image, width, height))
}

/// Texels copied around the gradient's edge.
pub const GRADIENT_BORDER: u32 = 1;

/// The texture's tile and how strongly it lies over the theme, or None for none.
pub fn texture(theme: &CoreSpaceTheme) -> Option<(Arc<RenderImage>, f32)> {
    let strength = match theme.texture {
        CoreThemeTexture::Grain => 0.8,
        CoreThemeTexture::Sand => 0.15,
        CoreThemeTexture::Denim => 0.6,
        CoreThemeTexture::Tweed => 0.4,
    };
    let opacity = (theme.noise * strength) as f32;
    if opacity <= 0. {
        return None;
    }
    let name = format!("{:?}", theme.texture);
    let image = TEXTURES.with(|cache| cache.borrow().get(&name).cloned()).unwrap_or_else(|| {
        let tile = texture_tile(theme.texture);
        let side = (TEXTURE_TILE * 2.) as u32;
        let image = to_image(
            side,
            side,
            tile.chunks_exact(4).map(|p| {
                let alpha = p[3] as f32 / 255.;
                // The tile's bytes are straight color under its alpha; `to_image` takes premultiplied.
                [p[0] as f32 / 255. * alpha, p[1] as f32 / 255. * alpha, p[2] as f32 / 255. * alpha, alpha]
            }),
        );
        TEXTURES.with(|cache| cache.borrow_mut().insert(name, image.clone()));
        image
    });
    Some((image, opacity))
}

fn color(color: &CoreThemeColor, alpha: f32) -> Rgba {
    Rgba { r: color.red as f32, g: color.green as f32, b: color.blue as f32, a: alpha }
}

pub fn command_selection(theme: &CoreSpaceTheme) -> Option<Rgba> {
    openarc_core::space_theme::command_tint(theme.colors.first()?.clone()).map(|c| color(&c, 1.))
}

/// The key color 45 % of the way to black, for white content.
pub fn accent_fill(theme: &CoreSpaceTheme) -> Rgba {
    let key = &theme.colors[0];
    let darken = |value: f64| (value * 0.55) as f32;
    Rgba { r: darken(key.red), g: darken(key.green), b: darken(key.blue), a: 1. }
}

/// The sidebar's colors on a theme: light text on dark colors and dark text on light ones, rows titled in the
/// theme's title color, the selection tinted with it.
pub fn sidebar_theme(theme: &CoreSpaceTheme, window_dark: bool) -> Theme {
    let Some(palette) = chrome_palette(theme, window_dark) else {
        return if window_dark { Theme::dark() } else { Theme::light() };
    };
    let mut chrome = if palette.is_light_content { Theme::light() } else { Theme::dark() };
    chrome.sidebar_row_text = color(&palette.title, 1.);
    chrome.row_selected = color(&palette.tinted_light, if palette.is_light_content { 0.5 } else { 0.2 });
    chrome
}

/// Shared by browser windows and the live first-run preview.
pub fn background_layer(
    space_theme: &CoreSpaceTheme,
    size: gpui::Size<gpui::Pixels>,
    window_dark: bool,
    opacity: f32,
    radius: gpui::Pixels,
) -> Option<gpui::Div> {
    use gpui::{div, prelude::*, px};
    let aspect = f32::from(size.width) / f32::from(size.height).max(1.);
    let dark = draws_dark(space_theme, window_dark);
    let (gradient, width, height) = gradient(space_theme, aspect, dark)?;
    // The image's border lies past the edges, as `gradient` asks.
    let border = GRADIENT_BORDER as f32;
    let mut layer = div().absolute().inset_0().opacity(opacity).child(
        gpui::img(gradient)
            .rounded(radius)
            .absolute()
            .left(gpui::relative(-border / width as f32))
            .top(gpui::relative(-border / height as f32))
            .w(gpui::relative(1. + 2. * border / width as f32))
            .h(gpui::relative(1. + 2. * border / height as f32))
            .object_fit(gpui::ObjectFit::Fill),
    );
    if let Some((tile, strength)) = texture(space_theme) {
        // The tile repeats over the window, 100 pt a side.
        let side = px(TEXTURE_TILE);
        let columns = (f32::from(size.width) / TEXTURE_TILE).ceil() as usize;
        let rows = (f32::from(size.height) / TEXTURE_TILE).ceil() as usize;
        let mut tiles = div().absolute().inset_0().opacity(strength);
        for row in 0..rows {
            for column in 0..columns {
                tiles = tiles.child(
                    gpui::img(tile.clone()).absolute().left(side * column as f32).top(side * row as f32).size(side),
                );
            }
        }
        layer = layer.child(tiles);
    }
    Some(layer)
}

/// A page reads the committed Space of its own window at document start, even when
/// another window is active. A draft or a private window never publishes colors.
#[cfg(target_os = "macos")]
pub(crate) mod sharing {
    use super::*;
    use crate::{engine::PageId, ui::settings::prefs};
    use std::rc::Rc;

    #[derive(Default, Clone)]
    pub struct WindowColors(Rc<RefCell<Option<String>>>);

    thread_local! {
        static OWNERS: RefCell<HashMap<PageId, WindowColors>> = RefCell::default();
    }

    pub struct Registration(PageId, WindowColors);

    impl WindowColors {
        pub fn update(&self, color: Option<&String>) {
            if self.0.borrow().as_ref() != color {
                *self.0.borrow_mut() = color.cloned();
            }
        }

        pub fn attach(&self, page: PageId) -> Registration {
            OWNERS.with(|owners| owners.borrow_mut().insert(page, self.clone()));
            Registration(page, self.clone())
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            OWNERS.with(|owners| {
                let mut owners = owners.borrow_mut();
                // A tab can already be attached to its next window.
                if owners.get(&self.0).is_some_and(|owner| Rc::ptr_eq(&owner.0, &self.1.0)) {
                    owners.remove(&self.0);
                }
            });
        }
    }

    pub fn script(page: PageId) -> Option<String> {
        if !prefs::flag(prefs::key::SHARES_THEME, true) || crate::userscripts::is_private_page(page) {
            return None;
        }
        let color = OWNERS.with(|owners| owners.borrow().get(&page)?.0.borrow().clone())?;
        openarc_core::space_theme::page_script(from_stored(color)?)
    }

    #[test]
    fn colors_follow_the_page_across_windows_and_stop_on_close() {
        let first = WindowColors::default();
        let second = WindowColors::default();
        let page = 872_332;
        let old = first.attach(page);
        let colors = openarc_core::space_theme::preset(
            CoreThemeColor { red: 1., green: 0., blue: 0. },
            1,
            openarc_core::space_theme::CoreThemeWheel::Analogous,
        );
        let color = stored(colors);
        first.update(color.as_ref());
        assert!(script(page).is_some());
        let new = second.attach(page);
        drop(old);
        assert!(script(page).is_none());
        second.update(color.as_ref());
        assert!(script(page).is_some());
        drop(new);
        assert!(script(page).is_none());
    }
}

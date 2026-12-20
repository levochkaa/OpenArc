//! File ▸ Capture in Portrait Mode (or an Option-click on the site controls' Capture Full Page), as the Mac app's
//! `BrowserPortraitCaptureView`: the page's picture on a backdrop in a dark card over the page's middle. A slider picks
//! the backdrop's hue, or a plain gray or black at its ends; the row under it puts the desktop picture or the site's
//! color behind the page and the OpenArc mark in its corner (`browser.portrait.watermark`, the Mac app's setting). The
//! button on top copies the result, with the capture's sound and note, the one beside it saves it. Escape or a click
//! outside closes it.

use std::sync::Arc;

use gpui::{
    Context, Image, ImageFormat, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement as _, Pixels, Point, StatefulInteractiveElement as _, Styled as _, Window, actions, div, img, point,
    px, rgb,
};
use openarc_native::commands::{PortraitBackdrop, portrait_compose, portrait_slider};

use super::{BrowserWindow, area_capture::AreaCaptureHost as _};
use crate::ui::settings::strings::t;

actions!(openarc, [CaptureInPortraitMode]);

/// The card's size, as `BrowserPortraitCaptureView.size`.
const WIDTH: f32 = 260.;
const HEIGHT: f32 = 250.;
/// Whether pictures carry the mark (`BrowserPortraitCaptureView.watermarkDefaultsKey`).
const WATERMARK: &str = "browser.portrait.watermark";
/// The preview's canvas, which keeps the copy's proportions.
const PREVIEW_CANVAS: (f64, f64) = (960., 512.);
const SLIDER_WIDTH: f32 = WIDTH - 20.;

pub(super) struct PortraitCard {
    page_png: Arc<Vec<u8>>,
    /// The knob's place on the rainbow, which is the backdrop's hue unless a swatch was picked.
    value: f64,
    plain: Option<PortraitBackdrop>,
    /// The desktop picture or the site's color instead of the slider's backdrop.
    chosen: Option<PortraitBackdrop>,
    watermark: bool,
    preview: Option<Arc<Image>>,
    slider: Option<Arc<Image>>,
    slider_scale: f32,
    /// The card's top left corner in the window.
    origin: Point<Pixels>,
    sliding: bool,
    /// Escape closes the card wherever the keyboard is in the window, as the Mac app's key monitor does.
    _escape: gpui::Subscription,
}

impl PortraitCard {
    fn backdrop(&self) -> PortraitBackdrop {
        self.chosen.or(self.plain).unwrap_or(PortraitBackdrop::Hue(self.value))
    }

    /// Wallpaper or Site Color: on, or back to the slider's backdrop when it already was.
    fn choose(&mut self, backdrop: PortraitBackdrop, scale: f32) {
        self.chosen = (self.chosen != Some(backdrop)).then_some(backdrop);
        self.refresh(scale);
    }

    fn toggle_watermark(&mut self, scale: f32) {
        self.watermark = !self.watermark;
        crate::ui::settings::prefs::set_flag(WATERMARK, self.watermark);
        self.refresh(scale);
    }

    fn refresh(&mut self, scale: f32) {
        self.preview = portrait_compose(&self.page_png, self.backdrop(), self.watermark, Some(PREVIEW_CANVAS))
            .map(|png| Arc::new(Image::from_bytes(ImageFormat::PNG, png)));
        self.slider = portrait_slider(self.value, f64::from(SLIDER_WIDTH), f64::from(scale))
            .map(|png| Arc::new(Image::from_bytes(ImageFormat::PNG, png)));
        self.slider_scale = scale;
    }

    /// A press or drag at `x` on the slider, from its left edge: a swatch at an end, or the knob along the track.
    fn slide(&mut self, x: f32, scale: f32) {
        let track = (32., SLIDER_WIDTH - 64.);
        self.chosen = None;
        if x < 24. {
            self.plain = Some(PortraitBackdrop::Gray);
        } else if x > SLIDER_WIDTH - 24. {
            self.plain = Some(PortraitBackdrop::Black);
        } else {
            self.plain = None;
            self.value = f64::from(((x - track.0) / track.1.max(1.)).clamp(0., 1.));
        }
        self.refresh(scale);
    }
}

impl BrowserWindow {
    /// Capture in Portrait Mode: the shown page's picture, then the card over the page's middle.
    pub(super) fn capture_in_portrait_mode(
        &mut self,
        _: &CaptureInPortraitMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_capture_area() {
            return;
        }
        let Some(page) = self.shown_page_id() else { return };
        let (sender, receiver) = async_channel::bounded(1);
        self.engine.capture_region(
            page,
            [0., 0., 1., 1.],
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(png) = receiver.recv().await.ok().flatten() else { return };
            this.update_in(cx, |this, window, cx| {
                if this.shown_page_id() == Some(page) {
                    this.present_portrait(png, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn present_portrait(&mut self, png: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        let (left, width) = self.page_frame_at_rest(size.width);
        let top = self.page_top();
        let bottom = size.height - super::theme::CONTENT_EDGE_INSET;
        let origin =
            point((left + width / 2. - px(WIDTH / 2.)).round(), ((top + bottom) / 2. - px(HEIGHT / 2.)).round());
        let browser = cx.entity().downgrade();
        let owner = window.window_handle();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == owner
                && event.keystroke.key == "escape"
                && !event.keystroke.modifiers.modified()
            {
                browser.update(cx, |this, cx| this.dismiss_portrait(window, cx)).ok();
                cx.stop_propagation();
            }
        });
        let mut card = PortraitCard {
            page_png: Arc::new(png),
            value: 0.85,
            plain: None,
            chosen: None,
            watermark: crate::ui::settings::prefs::flag(WATERMARK, false),
            preview: None,
            slider: None,
            slider_scale: 0.,
            origin,
            sliding: false,
            _escape: escape,
        };
        card.refresh(window.scale_factor());
        // The native page can still own the keyboard after the Command Bar closes.
        if let Some(live) = self.session.shown_tab().and_then(|tab| self.pages.get(tab.id())) {
            live.surface.yield_focus();
        }
        window.focus(&self.focus_handle, cx);
        self.portrait = Some(card);
        cx.notify();
    }

    pub(super) fn dismiss_portrait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.portrait.take().is_some() {
            self.focus_page(window, cx);
            cx.notify();
        }
    }

    /// The button: the picture at the copy's size goes to the clipboard, with the capture's sound and note.
    fn copy_portrait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.portrait.as_ref() else { return };
        let Some(png) = portrait_compose(&card.page_png, card.backdrop(), card.watermark, None) else { return };
        self.dismiss_portrait(window, cx);
        let image = Image::from_bytes(ImageFormat::PNG, png.clone());
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
        super::area_capture::play_capture_sound();
        self.capture_copied(png, cx);
    }

    /// Save…: a PNG where the save panel says; the card closes once it is written.
    fn save_portrait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.portrait.as_ref() else { return };
        let Some(png) = portrait_compose(&card.page_png, card.backdrop(), card.watermark, None) else { return };
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let directory = home.map(std::path::PathBuf::from).unwrap_or_default().join("Downloads");
        let panel = crate::ui::dialogs::FilePanel { types: &["public.png"], title: "", message: "" };
        let name = format!("{}.png", t("browser.capture.file_name"));
        let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &directory);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = chosen.await else { return };
            if std::fs::write(&path, &png).is_ok() {
                this.update_in(cx, |this, window, cx| this.dismiss_portrait(window, cx)).ok();
            }
        })
        .detach();
    }

    pub(super) fn render_portrait(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let scale = window.scale_factor();
        let card = self.portrait.as_mut()?;
        if card.slider_scale != scale {
            card.refresh(scale);
        }
        let origin = card.origin;
        let preview = card.preview.clone();
        let slider = card.slider.clone();
        let backdrop = card.backdrop();
        let watermark = card.watermark;
        let slider_left = origin.x + px(10.);
        // Children sit inside the card's 1 pt border, where AppKit's subviews take the bounds' corner: 1 pt less.
        let slide = move |this: &mut Self, x: Pixels, window: &mut Window, cx: &mut Context<Self>| {
            let scale = window.scale_factor();
            if let Some(card) = this.portrait.as_mut() {
                card.slide(f32::from(x - slider_left), scale);
                cx.notify();
            }
        };
        let button = div()
            .id("browser.capture.portrait.copy")
            .role(gpui::Role::Button)
            .accessibility_id("browser.capture.portrait.copy")
            .aria_label(t("browser.capture.portrait"))
            .absolute()
            .left(px(9.))
            .top(px(13.))
            .w(px(202.))
            .h(px(25.))
            .rounded(px(6.))
            .bg(rgb(0x2b2b2b))
            .border_1()
            .border_color(rgb(0x212121))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .text_color(gpui::rgba(0xffffffd9))
            .child(t("browser.capture.portrait"))
            .active(|style| style.bg(rgb(0x3a3a3a)))
            .on_click(cx.listener(|this, _, window, cx| this.copy_portrait(window, cx)));
        let save = div()
            .id("browser.capture.portrait.save")
            .role(gpui::Role::Button)
            .accessibility_id("browser.capture.portrait.save")
            .aria_label(t("browser.capture.card.save"))
            .absolute()
            .left(px(217.))
            .top(px(13.))
            .w(px(32.))
            .h(px(25.))
            .rounded(px(6.))
            .bg(rgb(0x2b2b2b))
            .border_1()
            .border_color(rgb(0x212121))
            .flex()
            .items_center()
            .justify_center()
            .child({
                let glyph =
                    crate::ui::symbols::symbol("square.and.arrow.down", 13., crate::ui::symbols::Weight::Regular);
                gpui::svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(gpui::rgba(0xffffffd9))
            })
            .active(|style| style.bg(rgb(0x3a3a3a)))
            .on_click(cx.listener(|this, _, window, cx| this.save_portrait(window, cx)));
        // Wallpaper, Site Color and Watermark: small push-on buttons, lit while on.
        let chip = |index: usize, id: &'static str, title: &str, on: bool| {
            div()
                .id(id)
                .role(gpui::Role::Button)
                .accessibility_id(id)
                .aria_label(title.to_owned())
                .absolute()
                .left(px(9. + index as f32 * 82.))
                .top(px(218.))
                .w(px(76.))
                .h(px(20.))
                .rounded(px(5.))
                .bg(if on { rgb(0x0a84ff) } else { rgb(0x2b2b2b) })
                .border_1()
                .border_color(rgb(0x212121))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.))
                .text_color(gpui::rgba(0xffffffd9))
                .child(title.to_owned())
        };
        let wallpaper = chip(
            0,
            "browser.capture.portrait.wallpaper",
            &t("browser.capture.portrait.wallpaper"),
            backdrop == PortraitBackdrop::Wallpaper,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            let scale = window.scale_factor();
            if let Some(card) = this.portrait.as_mut() {
                card.choose(PortraitBackdrop::Wallpaper, scale);
                cx.notify();
            }
        }));
        let site_color = chip(
            1,
            "browser.capture.portrait.site-color",
            &t("browser.capture.portrait.site_color"),
            backdrop == PortraitBackdrop::SiteColor,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            let scale = window.scale_factor();
            if let Some(card) = this.portrait.as_mut() {
                card.choose(PortraitBackdrop::SiteColor, scale);
                cx.notify();
            }
        }));
        let mark = chip(2, "browser.capture.portrait.watermark", &t("browser.capture.portrait.watermark"), watermark)
            .on_click(cx.listener(|this, _, window, cx| {
                let scale = window.scale_factor();
                if let Some(card) = this.portrait.as_mut() {
                    card.toggle_watermark(scale);
                    cx.notify();
                }
            }));
        let preview = div()
            .absolute()
            .left(px(9.))
            .top(px(49.))
            .w(px(240.))
            .h(px(128.))
            .rounded(px(8.))
            .overflow_hidden()
            .children(preview.map(|image| img(image).w(px(240.)).h(px(128.)).rounded(px(8.))));
        let slider = div()
            .id("browser.capture.portrait.slider")
            .absolute()
            .left(px(9.))
            .top(px(181.))
            .w(px(SLIDER_WIDTH))
            .h(px(30.))
            .children(slider.map(|image| img(image).w(px(SLIDER_WIDTH)).h(px(30.))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(card) = this.portrait.as_mut() {
                        card.sliding = true;
                    }
                    slide(this, event.position.x, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                if this.portrait.as_ref().is_some_and(|card| card.sliding) && event.dragging() {
                    slide(this, event.position.x, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some(card) = this.portrait.as_mut() {
                        card.sliding = false;
                    }
                }),
            );
        Some(
            div()
                .id("browser.capture.portrait")
                .absolute()
                .left(origin.x)
                .top(origin.y)
                .w(px(WIDTH))
                .h(px(HEIGHT))
                .rounded(px(20.))
                .bg(rgb(0x191919))
                .border_1()
                .border_color(gpui::rgba(0xffffff26))
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, window, cx| this.dismiss_portrait(window, cx)))
                .child(crate::platform::over_pages::marker_rounded(px(20.)))
                .child(button)
                .child(save)
                .child(preview)
                .child(slider)
                .child(wallpaper)
                .child(site_color)
                .child(mark)
                .into_any_element(),
        )
    }
}

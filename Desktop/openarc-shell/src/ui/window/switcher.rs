//! The tab switcher's place in the window (`ui/tab_switcher.rs` draws it): Control-Tab opens it, letting go of
//! Control shows the chosen tab, and each tab's picture is taken by its engine as the window leaves it.

use gpui::{AnyElement, Context, ModifiersChangedEvent, Window, anchored, deferred, point, prelude::*};

use super::BrowserWindow;
use crate::ui::{
    tab_switcher::{self, CancelTabSwitcher, CardTab, ShowNextTab, ShowPreviousTab, TabSwitcher},
    theme::Theme,
};

/// The pictures of the tabs the window has left, for the switcher's cards.
#[derive(Default)]
pub(super) struct TabPreviews {
    images: std::collections::HashMap<String, std::sync::Arc<image::RgbaImage>>,
    /// Each picture cut to the frames it shows in, by tab and frame width.
    filled: std::collections::HashMap<(String, u32), std::sync::Arc<gpui::RenderImage>>,
    /// The latest picture asked of each tab; an earlier one that answers late is dropped.
    requests: std::collections::HashMap<String, u64>,
    next_request: u64,
    /// Counts the switchers opened, so a late presentation of one closed meanwhile is dropped.
    opened: u64,
    /// Where the window's last frame drew each tab shown by the shell itself (a note, an Easel), in the window.
    drawn: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>>>,
}

impl TabPreviews {
    /// A note's or an Easel's view, noting where the frame draws it, so the switcher's card can show it.
    pub(super) fn drawn(&self, tab: &str, view: AnyElement) -> AnyElement {
        let (drawn, tab) = (self.drawn.clone(), tab.to_owned());
        gpui::div()
            .relative()
            .size_full()
            .child(view)
            .child(
                gpui::canvas(
                    move |bounds, _, _| {
                        drawn.borrow_mut().insert(tab, bounds);
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

impl BrowserWindow {
    pub(super) fn show_next_tab_in_switcher(&mut self, _: &ShowNextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.advance_tab_switcher(false, window, cx);
    }

    pub(super) fn show_previous_tab_in_switcher(
        &mut self,
        _: &ShowPreviousTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.advance_tab_switcher(true, window, cx);
    }

    pub(super) fn cancel_tab_switcher(&mut self, _: &CancelTabSwitcher, _: &mut Window, cx: &mut Context<Self>) {
        if self.tab_switcher.take().is_some() {
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    /// Control-Tab: the switcher opens on the next card, which shows after a moment; again while it is open, the
    /// choice moves on.
    fn advance_tab_switcher(&mut self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(switcher) = &mut self.tab_switcher {
            switcher.advance(reverse);
            cx.notify();
            return;
        }
        if let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            self.capture_tab_previews(&shown, cx);
        }
        self.capture_drawn_previews(&[], window);
        let Some(switcher) = TabSwitcher::open(self.session.switcher_cards(tab_switcher::MAXIMUM_CARDS), reverse)
        else {
            return;
        };
        self.tab_switcher = Some(switcher);
        self.tab_previews.opened += 1;
        let opened = self.tab_previews.opened;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(tab_switcher::PRESENTATION_DELAY).await;
            this.update(cx, |this, cx| {
                if let Some(switcher) = this.tab_switcher.as_mut().filter(|_| this.tab_previews.opened == opened) {
                    switcher.visible = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        // A page's own window (Windows, Linux) keeps Control's release from the window: the keyboard's state tells.
        if crate::platform::pages_cover_the_window() && openarc_native::control_down().is_some() {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(30)).await;
                    let open = this
                        .update_in(cx, |this, window, cx| {
                            if this.tab_switcher.is_none() || this.tab_previews.opened != opened {
                                return false;
                            }
                            if openarc_native::control_down() == Some(false) && !crate::agent::ui_holds_control() {
                                this.choose_in_tab_switcher(window, cx);
                                return false;
                            }
                            true
                        })
                        .unwrap_or(false);
                    if !open {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// Control let go: the chosen tab shows.
    pub(super) fn tab_switcher_modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.modifiers.control {
            return;
        }
        self.choose_in_tab_switcher(window, cx);
    }

    /// Shows the tab chosen in the switcher and closes it.
    fn choose_in_tab_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(switcher) = self.tab_switcher.take() else { return };
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        if shown.as_deref() != Some(switcher.selected.as_str()) && self.session.tab(&switcher.selected).is_some() {
            self.select_tab(&switcher.selected, window, cx);
        }
        cx.notify();
    }

    /// Asks the engine for pictures of a tab's page and of the other panes of its Split View, as the window
    /// leaves them; the switcher shows each once it comes.
    pub(super) fn capture_tab_previews(&mut self, tab: &str, cx: &mut Context<Self>) {
        for pane in self.session.shown_split_panes(tab) {
            // A note or an Easel is drawn by the window (`capture_drawn_previews`), whatever page it may keep.
            let url = self.session.tab(&pane).map(|tab| tab.url().to_owned()).unwrap_or_default();
            if crate::notes::note_id(&url).is_some() || crate::easels::easel_id(&url).is_some() {
                continue;
            }
            let Some(page) = self.pages.get(&pane).map(|live| live.page) else { continue };
            self.tab_previews.next_request += 1;
            let request = self.tab_previews.next_request;
            self.tab_previews.requests.insert(pane.clone(), request);
            // The engine may answer at once, inside this update: the answer waits for the next turn.
            let (sender, receiver) = async_channel::bounded(1);
            self.engine.capture_preview(
                page,
                tab_switcher::PREVIEW_PIXEL_WIDTH,
                Box::new(move |png| {
                    sender.try_send(png).ok();
                }),
            );
            cx.spawn(async move |this, cx| {
                let png = receiver.recv().await.ok().flatten();
                this.update(cx, |this, cx| {
                    if this.tab_previews.requests.get(&pane) != Some(&request) {
                        return;
                    }
                    this.tab_previews.requests.remove(&pane);
                    if let Some(image) = png.as_deref().and_then(|png| image::load_from_memory(png).ok()) {
                        // GPUI takes BGRA.
                        let mut image = image.into_rgba8();
                        for pixel in image.chunks_exact_mut(4) {
                            pixel.swap(0, 2);
                        }
                        this.tab_previews.filled.retain(|(tab, _), _| *tab != pane);
                        this.tab_previews.images.insert(pane, std::sync::Arc::new(image));
                        if this.tab_switcher.is_some() {
                            cx.notify();
                        }
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Draws what the window's last frame showed of each note and Easel, but those in `kept`, into its card's
    /// picture, as AppKit draws such a view when the window leaves it: the frame rendered again off screen and cut
    /// to the view, at most the engine's preview width.
    pub(super) fn capture_drawn_previews(&mut self, kept: &[String], window: &mut Window) {
        let drawn: Vec<_> = self
            .tab_previews
            .drawn
            .borrow()
            .iter()
            .filter(|(tab, _)| !kept.contains(tab))
            .map(|(tab, bounds)| (tab.clone(), *bounds))
            .collect();
        if drawn.is_empty() {
            return;
        }
        let Ok(frame) = window.render_to_image() else { return };
        // The frame is BGRA, as GPUI takes a picture back: cropping and scaling treat every channel alike, so the
        // pixels keep that order.
        let frame_size = frame.size();
        let Some(frame) =
            image::RgbaImage::from_raw(frame_size.width.0 as u32, frame_size.height.0 as u32, frame.into_bytes())
        else {
            return;
        };
        let scale = window.scale_factor();
        for (tab, bounds) in drawn {
            let x = (f32::from(bounds.origin.x) * scale).round().max(0.) as u32;
            let y = (f32::from(bounds.origin.y) * scale).round().max(0.) as u32;
            let width = ((f32::from(bounds.size.width) * scale).round() as u32).min(frame.width().saturating_sub(x));
            let height = ((f32::from(bounds.size.height) * scale).round() as u32).min(frame.height().saturating_sub(y));
            if width == 0 || height == 0 {
                continue;
            }
            let view = image::imageops::crop_imm(&frame, x, y, width, height).to_image();
            let most = tab_switcher::PREVIEW_PIXEL_WIDTH as u32;
            let picture = if width > most {
                let height = ((height as f32 * most as f32 / width as f32).round() as u32).max(1);
                image::imageops::resize(&view, most, height, image::imageops::FilterType::Triangle)
            } else {
                view
            };
            self.tab_previews.requests.remove(&tab);
            self.tab_previews.filled.retain(|(filled, _), _| *filled != tab);
            self.tab_previews.images.insert(tab, std::sync::Arc::new(picture));
        }
    }

    /// The switcher over the middle of the window, once it shows.
    pub(super) fn render_tab_switcher(&mut self, theme: &Theme, window: &Window) -> Option<AnyElement> {
        // The frame being laid out notes again which notes and Easels it draws.
        self.tab_previews.drawn.borrow_mut().clear();
        // Tabs closed while it is open leave it; with one card left, nothing is left to switch to.
        let session = &self.session;
        let previews = &mut self.tab_previews;
        previews.images.retain(|tab, _| session.tab(tab).is_some());
        previews.filled.retain(|(tab, _), _| session.tab(tab).is_some());
        let switcher = self.tab_switcher.as_mut()?;
        for (tab, _) in switcher.cards.clone() {
            if session.tab(&tab).is_none() {
                switcher.remove_tab(&tab);
            }
        }
        for (_, panes) in &mut switcher.cards {
            panes.retain(|pane| session.tab(pane).is_some());
        }
        if !switcher.visible || switcher.cards.is_empty() {
            return None;
        }
        let mut card = |id: &str, panes: usize| {
            let tab = session.tab(id);
            let width = tab_switcher::preview_width(panes);
            let preview = previews.images.get(id).map(|picture| {
                previews
                    .filled
                    .entry((id.to_owned(), f32::from(width).to_bits()))
                    .or_insert_with(|| tab_switcher::filled_preview(picture, width))
                    .clone()
            });
            CardTab {
                title: tab.map(|tab| tab.display_title()).unwrap_or_default().into(),
                url: tab.map(|tab| tab.url().to_owned()).unwrap_or_default(),
                preview,
            }
        };
        let cards: Vec<_> = switcher
            .cards
            .iter()
            .map(|(id, panes)| {
                let split = panes.len() > 1;
                (
                    card(id, 1),
                    if split { panes.iter().map(|pane| card(pane, panes.len())).collect() } else { Vec::new() },
                )
            })
            .collect();
        // The chosen card takes the Space's color, as the sidebar's selection does.
        let tint = crate::ui::space_theme::theme(session.selected_space())
            .and_then(|theme| theme.colors.first().cloned())
            .map(|key| gpui::Rgba { r: key.red as f32, g: key.green as f32, b: key.blue as f32, a: 0.3 });
        let viewport = window.viewport_size();
        let size = tab_switcher::panel_size(viewport, cards.len());
        let panel = tab_switcher::render(switcher, cards, viewport, tint, theme, card_icon);
        let origin = point((viewport.width - size.width) / 2., (viewport.height - size.height) / 2.);
        let panel = gpui::div()
            .relative()
            .child(panel)
            .child(crate::platform::over_pages::marker_rounded(tab_switcher::PANEL_RADIUS));
        Some(deferred(anchored().position(origin).child(panel)).with_priority(2).into_any_element())
    }
}

/// A card's site icon (its own, its site's recorded one, or the icon service's, as the sidebar's row shows it); a page
/// without one shows a globe, where the sidebar's row shows a plain square.
fn card_icon(url: &str, theme: &Theme) -> AnyElement {
    if crate::easels::easel_id(url).is_some()
        || crate::notes::note_id(url).is_some()
        || crate::ui::favicons::shown_icon(url).is_some()
    {
        return super::sidebar::page_icon(url, theme);
    }
    let glyph = crate::ui::symbols::symbol("globe", 13., crate::ui::symbols::Weight::Regular);
    let side = f32::from(tab_switcher::ICON_SIZE);
    let scale = (side / f32::from(glyph.size.width)).min(side / f32::from(glyph.size.height));
    gpui::div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            gpui::svg()
                .path(glyph.path)
                .w(glyph.size.width * scale)
                .h(glyph.size.height * scale)
                .text_color(theme.secondary_text),
        )
        .into_any_element()
}

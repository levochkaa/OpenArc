//! View ▸ Customize Toolbar…, as the Mac app's `BrowserToolbarEditOverlay` and `BrowserToolbarCustomizePanel`: over
//! the toolbar each item is outlined (a flexible space dashed) and stops acting as a button; an item dragged along
//! the bar moves, one dragged off it goes back to the palette. The palette hangs 8 pt under the toolbar, centered on
//! it: a 640 pt card with the hint, a tile for everything the toolbar does not hold yet (flexible spaces always),
//! Restore Defaults and Done. A tile dragged onto the bar goes into the gap nearest the pointer.

use gpui::{
    AnyElement, Context, InteractiveElement as _, Pixels, Render, Role, Window, anchored, deferred, div, point,
    prelude::*, px, svg,
};
use openarc_core::toolbar::{toolbar_available, toolbar_inserting, toolbar_moving, toolbar_palette, toolbar_removing};

use super::{
    BrowserWindow,
    site_toolbar::{BAR_HEIGHT, FLEXIBLE_SPACE, item_title, layout_items, save_layout, store_items},
};
use crate::ui::{
    settings::{controls, strings::t},
    symbols::{Weight, symbol},
    theme::Theme,
};

/// The palette's card (`BrowserToolbarCustomizePanel.Layout`).
const PALETTE_WIDTH: f32 = 640.;
const TILE_WIDTH: f32 = 96.;
const TILE_HEIGHT: f32 = 62.;
const PALETTE_PADDING: f32 = 16.;
const HEADER_HEIGHT: f32 = 40.;
const FOOTER_HEIGHT: f32 = 52.;
const PALETTE_RADIUS: f32 = 12.;
/// The palette's top under the toolbar's bottom.
const PALETTE_GAP: f32 = 8.;

/// A toolbar item being dragged: from the bar (its index there) or from the palette.
#[derive(Clone)]
pub(super) struct DraggedToolbarItem {
    item: String,
    source: Option<usize>,
    width: Pixels,
}

impl Render for DraggedToolbarItem {
    /// The item as it showed: its symbol in its outline.
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        item_picture(&self.item, self.width, &theme)
    }
}

/// An item's picture while it is carried: its symbol on the card's color in its outline.
fn item_picture(item: &str, width: Pixels, theme: &Theme) -> gpui::Div {
    let name = openarc_core::toolbar::toolbar_symbol(item.to_owned()).unwrap_or_else(|| "command".to_owned());
    let glyph = symbol(&name, 13.5, Weight::Semibold);
    div()
        .w(width)
        .h(BAR_HEIGHT)
        .rounded(px(6.))
        .border_1()
        .border_color(gpui::Rgba { a: 0.5, ..theme.primary_text })
        .bg(gpui::Rgba { a: 0.7, ..theme.solid_background })
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(theme.secondary_text))
}

/// The gap nearest `x` among the items' frames (`BrowserToolbarEditOverlay.dropIndex`).
fn drop_index(x: Pixels, frames: &[gpui::Bounds<Pixels>], mirrored: bool) -> usize {
    frames
        .iter()
        .position(|frame| if mirrored { x > frame.center().x } else { x < frame.center().x })
        .unwrap_or(frames.len())
}

impl BrowserWindow {
    /// The overlay over the toolbar while it is customized, in the toolbar's coordinates from `left`, `top`.
    pub(super) fn render_toolbar_overlay(
        &mut self,
        left: Pixels,
        top: Pixels,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entries = self.bars.laid_out.clone();
        let frames: Vec<gpui::Bounds<Pixels>> = entries.iter().map(|(_, bounds)| *bounds).collect();
        let indicator = self.bars.drop_index.map(|index| {
            let edge = match frames.get(index) {
                Some(frame) if self.sidebar_on_right => frame.right() + px(1.),
                None if self.sidebar_on_right => frames.last().map_or(left, |frame| frame.left() - px(1.)),
                Some(frame) => frame.origin.x - px(1.),
                None => frames.last().map_or(left, |frame| frame.right() + px(1.)),
            };
            div()
                .absolute()
                .left(edge - left - px(1.))
                .top(px(3.))
                .w(px(2.))
                .h(BAR_HEIGHT - px(6.))
                .bg(theme.sidebar_drop_indicator)
        });
        let outline = theme.primary_text;
        let items = entries.into_iter().enumerate().map(|(index, (item, bounds))| {
            let dashed = item == FLEXIBLE_SPACE;
            let dragged = DraggedToolbarItem { item: item.clone(), source: Some(index), width: bounds.size.width };
            div()
                .id(gpui::SharedString::from(format!("browser.toolbar.customize.{index}")))
                .absolute()
                .left(bounds.origin.x - left + px(1.))
                .top(bounds.origin.y - top + px(1.))
                .w(bounds.size.width - px(2.))
                .h(bounds.size.height - px(2.))
                .rounded(px(6.))
                .border_1()
                .when(dashed, |frame| frame.border_dashed())
                .border_color(gpui::Rgba { a: 0.28, ..outline })
                .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
        });
        let frames_for_move = frames.clone();
        let frames_for_drop = frames;
        div()
            .id("browser.toolbar.customize-overlay")
            .accessibility_id("browser.toolbar.customize-overlay")
            .absolute()
            .size_full()
            // Over the overlay the items take no presses.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedToolbarItem>, _, cx| {
                let inside = event.bounds.contains(&event.event.position);
                let index = inside.then(|| drop_index(event.event.position.x, &frames_for_move, this.sidebar_on_right));
                if this.bars.drop_index != index {
                    this.bars.drop_index = index;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedToolbarItem, window, cx| {
                cx.stop_propagation();
                let Some(index) = this.bars.drop_index.take().or_else(|| {
                    let position = window.mouse_position();
                    Some(drop_index(position.x, &frames_for_drop, this.sidebar_on_right))
                }) else {
                    return;
                };
                let items = layout_items(this.sidebar_on_right);
                let changed = match dragged.source {
                    Some(source) => toolbar_moving(items, source as i64, index as i64),
                    None => toolbar_inserting(items, dragged.item.clone(), index as i64),
                };
                save_layout(changed, this.sidebar_on_right);
                super::windows::redraw_all(cx);
            }))
            .children(items)
            .children(indicator)
            .into_any_element()
    }

    /// The palette under the toolbar while it is customized.
    pub(super) fn render_toolbar_palette(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.bars.customizing {
            return None;
        }
        let (bar_left, bar_right, bar_bottom) = match (self.bars.laid_out.first(), self.bars.laid_out.last()) {
            (Some(first), Some(last)) if self.sidebar_on_right => (last.1.left(), first.1.right(), first.1.bottom()),
            (Some(first), Some(last)) => (first.1.origin.x, last.1.right(), first.1.bottom()),
            _ => return None,
        };
        let available = toolbar_available(layout_items(self.sidebar_on_right), toolbar_palette());
        let columns = (((PALETTE_WIDTH - PALETTE_PADDING * 2.) / TILE_WIDTH) as usize).max(1);
        let rows = available.len().div_ceil(columns);
        let height = HEADER_HEIGHT + rows as f32 * TILE_HEIGHT + FOOTER_HEIGHT;
        let center = (bar_left + bar_right) / 2.;
        let x = (center - px(PALETTE_WIDTH / 2.)).max(px(0.));
        let y = bar_bottom + px(PALETTE_GAP);
        let colors = controls::Colors::new(window);
        let tiles = available.into_iter().enumerate().map(|(index, item)| {
            let title = item_title(&item);
            let name = openarc_core::toolbar::toolbar_symbol(item.clone()).unwrap_or_else(|| "command".to_owned());
            let glyph = symbol(&name, 15., Weight::Medium);
            // The icon fills its 96 x 22 pt frame, scaled up to its height as the palette's image view scales it.
            let fit = (22. / f32::from(glyph.size.height)).min(TILE_WIDTH / f32::from(glyph.size.width));
            let dragged = DraggedToolbarItem { item: item.clone(), source: None, width: px(TILE_WIDTH) };
            div()
                .id(gpui::SharedString::from(format!("browser.toolbar.palette.{item}")))
                .accessibility_id(gpui::SharedString::from(format!("browser.toolbar.palette.{item}")))
                .role(Role::Button)
                .aria_label(title.clone())
                .absolute()
                .left(px(PALETTE_PADDING + (index % columns) as f32 * TILE_WIDTH))
                .top(px(HEADER_HEIGHT + (index / columns) as f32 * TILE_HEIGHT))
                .w(px(TILE_WIDTH))
                .h(px(TILE_HEIGHT))
                .child(
                    div().absolute().top(px(8.)).h(px(22.)).w_full().flex().items_center().justify_center().child(
                        svg()
                            .path(glyph.path)
                            .w(glyph.size.width * fit)
                            .h(glyph.size.height * fit)
                            .text_color(theme.primary_text),
                    ),
                )
                .child(
                    // The label's frame is 88 pt from 4 pt in; its text keeps a text cell's 2 pt inset and the
                    // line's 2 pt padding on each side, where a long title is cut short ("Open Extensi…").
                    div()
                        .absolute()
                        .left(px(4. + 4.))
                        .top(px(35.5))
                        .w(px(88. - 8.))
                        .h(px(16.))
                        .text_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(10.5))
                        // The label's text sits half a point over its frame's top (36 pt).
                        .line_height(px(13.))
                        .text_color(theme.secondary_text)
                        .child(title),
                )
                .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
        });
        let browser = cx.entity().downgrade();
        let reset = controls::button(
            "browser.toolbar.customize-reset",
            t("browser.toolbar.restore_defaults"),
            true,
            &colors,
            move |_, cx| {
                store_items(&openarc_core::toolbar::toolbar_standard());
                super::windows::redraw_all(cx);
            },
        );
        let done =
            controls::button("browser.toolbar.customize-done", t("browser.toolbar.customize_done"), true, &colors, {
                let browser = browser.clone();
                move |_, cx| {
                    browser.update(cx, |this, cx| this.end_toolbar_customization(cx)).ok();
                }
            });
        let card = div()
            .id("browser.toolbar.palette")
            .occlude()
            .w(px(PALETTE_WIDTH))
            .h(px(height))
            .rounded(px(PALETTE_RADIUS))
            .bg(theme.command_bar_panel_tint)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.3),
                offset: point(px(0.), px(8.)),
                blur_radius: px(14.),
                spread_radius: px(0.),
                inset: false,
            }])
            .relative()
            // An item dragged from the bar onto the palette leaves the bar.
            .on_drop(cx.listener(|this, dragged: &DraggedToolbarItem, _, cx| {
                cx.stop_propagation();
                this.remove_dragged_toolbar_item(dragged, cx);
            }))
            .child(
                // A label's frame 18 pt tall, 12 pt down: its text 2 pt in, at the frame's top in a line of the
                // system font's height.
                div()
                    .absolute()
                    .left(px(PALETTE_PADDING + 2.))
                    .top(px(12.))
                    .w(px(PALETTE_WIDTH - PALETTE_PADDING * 2. - 4.))
                    .h(px(18.))
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .child(t("browser.toolbar.customize_hint")),
            )
            .children(tiles)
            .child(
                div()
                    .absolute()
                    .right(px(PALETTE_PADDING))
                    .top(px(height - FOOTER_HEIGHT + 14.))
                    .flex()
                    .gap(px(8.))
                    .child(reset)
                    .child(done),
            );
        let card = card.child(crate::platform::over_pages::marker_rounded(px(PALETTE_RADIUS)));
        Some(deferred(anchored().position(point(x, y)).child(card)).with_priority(1).into_any_element())
    }

    /// An item the bar no longer holds: dragged off it, onto the palette or anywhere else.
    pub(super) fn remove_dragged_toolbar_item(&mut self, dragged: &DraggedToolbarItem, cx: &mut Context<Self>) {
        self.bars.drop_index = None;
        let Some(source) = dragged.source else {
            cx.notify();
            return;
        };
        let items = layout_items(self.sidebar_on_right);
        if !self.bars.laid_out.get(source).is_some_and(|(item, _)| items.get(source) == Some(item)) {
            return;
        }
        save_layout(toolbar_removing(items, source as i64), self.sidebar_on_right);
        super::windows::redraw_all(cx);
    }

    /// While the toolbar is customized and something is dragged, a layer over the page: the page takes none of the
    /// window's own drops, and a bar item let go there leaves the bar as anywhere else.
    pub(super) fn render_toolbar_page_drop(
        &self,
        frame: gpui::Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        (self.bars.customizing && cx.has_active_drag()).then(|| {
            div()
                .id("browser.toolbar.page-drop")
                .absolute()
                .left(frame.origin.x)
                .top(frame.origin.y)
                .w(frame.size.width)
                .h(frame.size.height)
                .on_drop(cx.listener(|this, dragged: &DraggedToolbarItem, _, cx| {
                    cx.stop_propagation();
                    this.remove_dragged_toolbar_item(dragged, cx);
                }))
                .into_any_element()
        })
    }

    /// The root's drop: a bar item let go anywhere but the bar leaves it, as AppKit's drag that ends without a
    /// destination.
    pub(super) fn toolbar_drop_actions(
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_drop(
            cx.listener(|this, dragged: &DraggedToolbarItem, _, cx| this.remove_dragged_toolbar_item(dragged, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_goes_into_the_gap_nearest_the_pointer() {
        let frame = |x: f32| gpui::Bounds::new(point(px(x), px(0.)), gpui::size(px(28.), px(28.)));
        let frames = [frame(6.), frame(40.), frame(74.)];
        assert_eq!(drop_index(px(10.), &frames, false), 0);
        assert_eq!(drop_index(px(30.), &frames, false), 1);
        assert_eq!(drop_index(px(60.), &frames, false), 2);
        assert_eq!(drop_index(px(95.), &frames, false), 3);
        let mirrored = [frame(74.), frame(40.), frame(6.)];
        for (index, x) in [95., 60., 30., 10.].into_iter().enumerate() {
            assert_eq!(drop_index(px(x), &mirrored, true), index);
        }
    }
}

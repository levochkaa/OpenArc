//! The cross at the end of a search field while it holds text: empties the field and leaves the caret in it.

use gpui::{AnyElement, App, Entity, Focusable as _, Hsla, MouseButton, Role, SharedString, div, prelude::*, px, svg};

use super::{
    settings::t,
    symbols::{Weight, symbol},
    text_input::TextInput,
};

/// The button's side; a field laid out by hand leaves this much room.
pub const SIDE: f32 = 16.;

/// The cross of `field`, in `color` and in `hover` under the pointer; none while the field is empty.
pub fn button(
    id: &'static str,
    field: &Entity<TextInput>,
    color: impl Into<Hsla>,
    hover: impl Into<Hsla>,
    cx: &App,
) -> Option<AnyElement> {
    if field.read(cx).text().is_empty() {
        return None;
    }
    let glyph = symbol("xmark.circle.fill", 12., Weight::Regular);
    let hover = hover.into();
    let field = field.clone();
    let button = div()
        .id(id)
        .group(id)
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(SharedString::from(t("browser.search.clear")))
        .size(px(SIDE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_default()
        // The field keeps the keyboard through the press.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| {
            field.update(cx, |field, cx| field.set_text("", false, cx));
            window.focus(&field.focus_handle(cx), cx);
        })
        .child(
            svg()
                .path(glyph.path)
                .w(glyph.size.width)
                .h(glyph.size.height)
                .text_color(color.into())
                .group_hover(id, move |glyph| glyph.text_color(hover)),
        );
    Some(button.into_any_element())
}

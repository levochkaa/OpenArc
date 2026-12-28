//! An element drawn through a linear fade toward one of its edges, as AppKit masks a view with a `CAGradientLayer`:
//! what it draws turns transparent along the fade instead of being covered by a color, so it fades the same over a
//! solid window and a translucent one. Quads and sprites (text, symbols, images) fade; shadows, underlines and paths
//! do not (`gpui::ContentFade`).

use gpui::{
    AnyElement, App, Bounds, ContentFade, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Window, point,
};

/// The edge a fade runs toward.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FadeEdge {
    Trailing,
    Bottom,
}

/// `child`, laid out as it is, drawn fully up to `width` before `inset` from `edge` and fading to nothing at `inset`
/// from it; past that it is not drawn.
pub fn fade_toward(edge: FadeEdge, inset: Pixels, width: Pixels, child: impl IntoElement) -> Fade {
    Fade { child: child.into_any_element(), line: None, edge, inset, width, remains: 0. }
}

/// `child` drawn fully at `from` and fading to nothing at `to`, both places in the window.
pub fn fade_between(from: Point<Pixels>, to: Point<Pixels>, child: impl IntoElement) -> Fade {
    Fade { line: Some((from, to)), ..fade_toward(FadeEdge::Trailing, gpui::px(0.), gpui::px(0.), child) }
}

pub struct Fade {
    child: AnyElement,
    /// The fade's own line in the window, whatever the child's bounds.
    line: Option<(Point<Pixels>, Point<Pixels>)>,
    edge: FadeEdge,
    inset: Pixels,
    width: Pixels,
    remains: f32,
}

impl Fade {
    /// Fades only to `remains` (0 to 1) of what the child draws, and keeps that much past the fade.
    pub fn remaining(mut self, remains: f32) -> Self {
        self.remains = remains.clamp(0., 1.);
        self
    }
}

/// Where a fade of `width` ending `inset` inside `bounds`' `edge` starts and ends, in window coordinates.
fn fade_line(bounds: Bounds<Pixels>, edge: FadeEdge, inset: Pixels, width: Pixels) -> (Point<Pixels>, Point<Pixels>) {
    match edge {
        FadeEdge::Trailing => {
            let end = bounds.right() - inset;
            let y = bounds.top();
            (point(end - width, y), point(end, y))
        }
        FadeEdge::Bottom => {
            let end = bounds.bottom() - inset;
            let x = bounds.left();
            (point(x, end - width), point(x, end))
        }
    }
}

impl Element for Fade {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (start, end) = self.line.unwrap_or_else(|| fade_line(bounds, self.edge, self.inset, self.width));
        window
            .with_content_fade(Some(ContentFade::new(start, end, self.remains)), |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::{FadeEdge, fade_line};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn a_fade_ends_inside_its_edge_and_starts_its_width_before() {
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(200.), px(28.)));
        // The address before the actions: gone 59 pt in from the row's end, whole 16 pt before that.
        assert_eq!(
            fade_line(bounds, FadeEdge::Trailing, px(59.), px(16.)),
            (point(px(135.), px(20.)), point(px(151.), px(20.)))
        );
        // The list above the tray: gone at the tray's top, 10 pt above the list's bottom, whole 8 pt above that.
        assert_eq!(
            fade_line(bounds, FadeEdge::Bottom, px(10.), px(8.)),
            (point(px(10.), px(30.)), point(px(10.), px(38.)))
        );
    }
}

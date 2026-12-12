//! A row's title under its press: cut to the width the row gives it at rest, then drawn smaller with the row, as the
//! AppKit row's layer scales the label it laid out once. Laid out again at the smaller size, the title would cut at
//! another character and its end would jump while the row is held.

use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, SharedString,
    ShapedLine, Style, TextRun, TruncateFrom, Window, px, relative,
};

/// The title `text` (its first line), cut with an ellipsis to `width` at the inherited text style's size, then drawn `scale` times as
/// large on a line `line_height` tall (already scaled). Fills the box it is given.
pub struct RowTitle {
    text: SharedString,
    width: Pixels,
    scale: f32,
    line_height: Pixels,
}

pub fn row_title(text: SharedString, width: Pixels, scale: f32, line_height: Pixels) -> RowTitle {
    // A title of several lines (an Easel's, typed with Return) shows its first, as the AppKit row's one-line label
    // does; a line shaped with its line breaks in it would abort.
    let text = match text.find(['\n', '\r']) {
        Some(end) => SharedString::from(text[..end].to_owned()),
        None => text,
    };
    RowTitle { text, width, scale, line_height }
}

/// The part of `text` that fits `width` at the style's size, with the ellipsis, and its runs: what GPUI's ellipsized
/// text shows at rest (whole when its shaped width fits).
fn fitted(
    text: SharedString,
    width: Pixels,
    run: &TextRun,
    font_size: Pixels,
    window: &Window,
) -> (SharedString, Vec<TextRun>) {
    let runs = vec![TextRun { len: text.len(), ..run.clone() }];
    if window.text_system().shape_line(text.clone(), font_size, &runs, None).width <= width {
        return (text, runs);
    }
    let mut wrapper = window.text_system().line_wrapper(run.font.clone(), font_size);
    let (text, runs) = wrapper.truncate_line(text, width, "…", &runs, TruncateFrom::End);
    (text, runs.into_owned())
}

impl Element for RowTitle {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;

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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        if self.text.is_empty() {
            return None;
        }
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = style.to_run(self.text.len());
        let (text, runs) = fitted(self.text.clone(), self.width.max(px(0.)), &run, font_size, window);
        Some(window.text_system().shape_line(text, font_size * self.scale, &runs, None))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        line: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(line) = line.take() {
            line.paint(bounds.origin, self.line_height, gpui::TextAlign::Left, None, window, cx).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::px;

    #[test]
    fn a_title_of_several_lines_shows_its_first() {
        assert_eq!(super::row_title("Moodboard\n- eggs\nmilk".into(), px(100.), 1., px(13.)).text, "Moodboard");
        assert_eq!(super::row_title("One line".into(), px(100.), 1., px(13.)).text, "One line");
    }
}

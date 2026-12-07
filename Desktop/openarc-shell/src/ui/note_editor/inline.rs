//! Lines of a paragraph that holds pictures beside its text, as an `NSTextView` lays out its text attachments: each
//! picture is a box in the line, as wide as it shows, standing on the line's baseline; a line takes the height of its
//! tallest picture over the text's descent, its text on the same baseline. Lines break after spaces and on either side
//! of a picture, a word longer than the line by its characters. GPUI's text shaping has no inline boxes, so the
//! editor breaks such a paragraph itself and shapes each run of text between pictures on its own line.

use std::{ops::Range, sync::Arc};

use gpui::{Pixels, RenderImage, ShapedLine, Size, TextRun, Window, px};
use unicode_segmentation::UnicodeSegmentation as _;

/// The bytes a picture takes in the text: its object replacement character.
const PICTURE_LENGTH: usize = super::IMAGE_CHARACTER.len_utf8();

/// What a line shows, from its leading edge.
pub(super) enum Piece {
    Text { range: Range<usize>, x: Pixels, line: ShapedLine },
    Picture { offset: usize, x: Pixels, image: Arc<RenderImage>, size: Size<Pixels> },
}

/// One line of the paragraph, its offsets and places from the paragraph's own start and top.
pub(super) struct InlineLine {
    pub range: Range<usize>,
    pub top: Pixels,
    pub height: Pixels,
    /// Where a line of plain text would start within this one: the text's baseline is the same as in such a line.
    pub text_top: Pixels,
    /// Where its pictures' bottoms stand, from the line's top.
    pub baseline: Pixels,
    pub pieces: Vec<Piece>,
}

impl InlineLine {
    /// The leading edge of the character at `local`, or the line's end.
    pub fn x_for(&self, local: usize) -> Pixels {
        let mut end = px(0.);
        for piece in &self.pieces {
            match piece {
                Piece::Text { range, x, line } => {
                    if local <= range.end && local >= range.start {
                        return *x + line.x_for_index(local - range.start);
                    }
                    end = *x + line.width;
                }
                Piece::Picture { offset, x, size, .. } => {
                    if local <= *offset {
                        return *x;
                    }
                    end = *x + size.width;
                }
            }
        }
        end
    }

    /// The offset nearest `x` in the line; past its end, the end before the spaces it broke after.
    pub fn index_for_x(&self, x: Pixels, text: &str, last: bool) -> usize {
        for piece in &self.pieces {
            match piece {
                Piece::Text { range, x: left, line } => {
                    if x < *left + line.width {
                        return range.start + line.closest_index_for_x(x - *left).min(range.len());
                    }
                }
                Piece::Picture { offset, x: left, size, .. } => {
                    if x < *left + size.width {
                        return if x < *left + size.width / 2. { *offset } else { offset + PICTURE_LENGTH };
                    }
                }
            }
        }
        self.visible_end(text, last)
    }

    /// The line's end, before the spaces a wrapped line broke after.
    pub fn visible_end(&self, text: &str, last: bool) -> usize {
        if last { self.range.end } else { self.range.start + text[self.range.clone()].trim_end().len() }
    }
}

/// How a paragraph's lines are measured and drawn.
pub(super) struct Metrics {
    pub font_size: Pixels,
    pub line_height: Pixels,
    /// The baseline's distance from the top of a line of plain text.
    pub baseline: Pixels,
    /// The font's descent, which a line with a picture keeps under its baseline.
    pub descent: Pixels,
}

/// Breaks `text` (the paragraph, pictures as their character) into lines `width` wide. `runs` style the text with
/// each picture as a zero-width space of the same length; `picture` gives the picture at an offset and its size.
pub(super) fn lay_out(
    text: &str,
    runs: &[TextRun],
    width: Pixels,
    metrics: &Metrics,
    picture: &mut dyn FnMut(usize) -> Option<(Arc<RenderImage>, Size<Pixels>)>,
    window: &mut Window,
) -> Vec<InlineLine> {
    let shown: String = text.replace(super::IMAGE_CHARACTER, "\u{200B}");
    let text_system = window.text_system().clone();
    let whole = text_system.shape_line(shown.clone().into(), metrics.font_size, runs, None);
    let pictures: Vec<(usize, Option<(Arc<RenderImage>, Size<Pixels>)>)> =
        text.match_indices(super::IMAGE_CHARACTER).map(|(offset, _)| (offset, picture(offset))).collect();
    let picture_width = |offset: usize| {
        pictures
            .iter()
            .find(|(at, _)| *at == offset)
            .and_then(|(_, found)| found.as_ref().map(|(_, size)| size.width))
            .unwrap_or_default()
    };
    // The width of a stretch, its pictures included and the spaces it ends with left out.
    let measure = |range: Range<usize>| {
        let trimmed = range.start + text[range.clone()].trim_end().len();
        let mut width = whole.x_for_index(trimmed) - whole.x_for_index(range.start);
        for (offset, _) in &pictures {
            if (range.start..trimmed).contains(offset) {
                width += picture_width(*offset);
            }
        }
        width
    };
    // Where a line may break: after a space before what is not one, and on either side of a picture.
    let mut breaks: Vec<usize> = Vec::new();
    let mut previous: Option<char> = None;
    for (offset, character) in text.char_indices() {
        if let Some(before) = previous
            && ((before.is_whitespace() && !character.is_whitespace())
                || before == super::IMAGE_CHARACTER
                || character == super::IMAGE_CHARACTER)
        {
            breaks.push(offset);
        }
        previous = Some(character);
    }
    breaks.push(text.len());
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    let mut fitting: Option<usize> = None;
    let mut index = 0;
    while index < breaks.len() {
        let candidate = breaks[index];
        if candidate <= start {
            index += 1;
            continue;
        }
        if measure(start..candidate) <= width {
            fitting = Some(candidate);
            index += 1;
            continue;
        }
        match fitting.take() {
            Some(end) => {
                lines.push(start..end);
                start = end;
            }
            None => {
                // A word wider than the line breaks between its characters.
                let mut end = start;
                for (offset, grapheme) in text[start..candidate].grapheme_indices(true) {
                    let next = start + offset + grapheme.len();
                    if end > start && measure(start..next) > width {
                        break;
                    }
                    end = next;
                }
                lines.push(start..end);
                start = end;
            }
        }
    }
    if start < text.len() || lines.is_empty() {
        lines.push(start..text.len());
    }
    let mut top = px(0.);
    lines
        .into_iter()
        .map(|range| {
            let mut pieces = Vec::new();
            let mut x = px(0.);
            let mut tallest = px(0.);
            let mut piece_start = range.start;
            let flush = |start: usize, end: usize, x: &mut Pixels, pieces: &mut Vec<Piece>| {
                if end > start {
                    let runs = slice_runs(runs, start..end);
                    let line =
                        text_system.shape_line(shown[start..end].to_owned().into(), metrics.font_size, &runs, None);
                    let width = line.width;
                    pieces.push(Piece::Text { range: start..end, x: *x, line });
                    *x += width;
                }
            };
            for (offset, found) in pictures.iter().filter(|(offset, _)| range.contains(offset)) {
                flush(piece_start, *offset, &mut x, &mut pieces);
                piece_start = offset + PICTURE_LENGTH;
                if let Some((image, size)) = found {
                    tallest = tallest.max(size.height);
                    pieces.push(Piece::Picture { offset: *offset, x, image: image.clone(), size: *size });
                    x += size.width;
                }
            }
            flush(piece_start, range.end, &mut x, &mut pieces);
            // The pictures stand on the text's baseline, the font's descent below them; a line of text alone keeps
            // its own height.
            let below = metrics.descent;
            let height = if tallest > px(0.) { metrics.line_height.max(tallest + below) } else { metrics.line_height };
            let below = if tallest > px(0.) { below } else { metrics.line_height - metrics.baseline };
            let line = InlineLine {
                range,
                top,
                height,
                text_top: height - below - metrics.baseline,
                baseline: height - below,
                pieces,
            };
            top += height;
            line
        })
        .collect()
}

/// The runs of `range`, as long as they reach into it.
fn slice_runs(runs: &[TextRun], range: Range<usize>) -> Vec<TextRun> {
    let mut sliced = Vec::new();
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let from = start.max(range.start);
        let to = end.min(range.end);
        if from < to {
            sliced.push(TextRun { len: to - from, ..run.clone() });
        }
        start = end;
    }
    sliced
}

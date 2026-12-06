//! An Easel over its tab's page, as the AppKit interface's `BrowserEaselView`: the canvas scrolls down the page at
//! a width of 1000 Easel points scaled to the view, the tools float at the bottom leading corner and Share at the
//! bottom trailing one. Shapes, pen strokes, text, pictures and page captures; selection with corner handles, moving
//! with alignment guides, resizing, the color picker above a selected shape and the text menu beside selected text,
//! typing in place, the object and canvas menus, undo, copy and paste. Every change is saved at once.

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc, sync::Arc};

use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, Corners, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, ExternalPaths, FocusHandle, Focusable, Font, FontWeight, Hsla, KeyBinding, LineCap, LineJoin,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, RenderImage,
    Role, ScrollHandle, SharedString, StrokeOptions, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window,
    WrappedLine, actions, canvas, div, fill, point, prelude::*, px, size, svg,
};
use openarc_core::easels::{
    self as core, CoreEaselCapture, CoreEaselColor, CoreEaselContent, CoreEaselDocument, CoreEaselFont,
    CoreEaselFontWeight, CoreEaselHandle, CoreEaselObject, CoreEaselPalette, CoreEaselPoint, CoreEaselRect,
    CoreEaselShape, CoreEaselShapeKind, CoreEaselSize, CoreEaselText, CoreEaselTextStyle,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::{
    easels::{
        self, EaselStore,
        editor::{self, EaselEditor, Tool},
    },
    notes::document::{byte_to_utf16, utf16_to_byte},
    ui::{
        symbols::{Weight, symbol},
        text_input,
        theme::{self, Theme},
    },
};

actions!(
    easel_editor,
    [
        DeleteObject,
        Cancel,
        BeginTyping,
        NudgeLeft,
        NudgeRight,
        NudgeUp,
        NudgeDown,
        NudgeLeftFar,
        NudgeRightFar,
        NudgeUpFar,
        NudgeDownFar,
        PickPointer,
        PickText,
        PickCircle,
        PickRectangle,
        PickArrow,
        PickPen,
        Undo,
        Redo,
        Backspace,
        Delete,
        DeleteWordBackward,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        TextStart,
        TextEnd,
        Newline,
    ]
);

/// The canvas with the keyboard: its keys pick tools and move the selection.
const CANVAS_CONTEXT: &str = "EaselCanvas";
/// Text being typed on the canvas.
const TEXT_CONTEXT: &str = "EaselText";

/// Text sits this far inside its box, in Easel points.
const TEXT_INSET: f64 = 5.;
const STROKE_WIDTH: f32 = 2.5;
const CARD_RADIUS: f32 = 10.;
/// The canvas runs this far past its last object, in Easel points.
const BOTTOM_ROOM: f64 = 400.;
const TOOL_PITCH: f32 = 38.;
const PANEL_HEIGHT: f32 = 44.;
const PANEL_INSET: f32 = 12.;
const DOT: f32 = 16.;
const DOT_PITCH: f32 = 21.;
const PLACEHOLDER: &str = "Start typing to enter text";

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    let key = |keys: String| crate::ui::keys(keys);
    let p = primary;
    let canvas = Some(CANVAS_CONTEXT);
    let text = Some(TEXT_CONTEXT);
    let word = if cfg!(target_os = "macos") { "alt" } else { "ctrl" };
    let mut bindings = vec![
        KeyBinding::new("backspace", DeleteObject, canvas),
        KeyBinding::new("delete", DeleteObject, canvas),
        KeyBinding::new("escape", Cancel, canvas),
        KeyBinding::new("enter", BeginTyping, canvas),
        KeyBinding::new("left", NudgeLeft, canvas),
        KeyBinding::new("right", NudgeRight, canvas),
        KeyBinding::new("up", NudgeUp, canvas),
        KeyBinding::new("down", NudgeDown, canvas),
        KeyBinding::new("shift-left", NudgeLeftFar, canvas),
        KeyBinding::new("shift-right", NudgeRightFar, canvas),
        KeyBinding::new("shift-up", NudgeUpFar, canvas),
        KeyBinding::new("shift-down", NudgeDownFar, canvas),
        KeyBinding::new("v", PickPointer, canvas),
        KeyBinding::new("t", PickText, canvas),
        KeyBinding::new("o", PickCircle, canvas),
        KeyBinding::new("r", PickRectangle, canvas),
        KeyBinding::new("a", PickArrow, canvas),
        KeyBinding::new("p", PickPen, canvas),
        KeyBinding::new(key(format!("{p}-z")), Undo, canvas),
        KeyBinding::new(key(format!("{p}-shift-z")), Redo, canvas),
        KeyBinding::new(key(format!("{p}-c")), text_input::Copy, canvas),
        KeyBinding::new(key(format!("{p}-x")), text_input::Cut, canvas),
        KeyBinding::new(key(format!("{p}-v")), text_input::Paste, canvas),
        KeyBinding::new("escape", Cancel, text),
        KeyBinding::new("backspace", Backspace, text),
        KeyBinding::new("shift-backspace", Backspace, text),
        KeyBinding::new("delete", Delete, text),
        KeyBinding::new(key(format!("{word}-backspace")), DeleteWordBackward, text),
        KeyBinding::new("left", Left, text),
        KeyBinding::new("right", Right, text),
        KeyBinding::new("up", Up, text),
        KeyBinding::new("down", Down, text),
        KeyBinding::new("shift-left", SelectLeft, text),
        KeyBinding::new("shift-right", SelectRight, text),
        KeyBinding::new("shift-up", SelectUp, text),
        KeyBinding::new("shift-down", SelectDown, text),
        KeyBinding::new(key(format!("{word}-left")), WordLeft, text),
        KeyBinding::new(key(format!("{word}-right")), WordRight, text),
        KeyBinding::new(key(format!("{word}-shift-left")), SelectWordLeft, text),
        KeyBinding::new(key(format!("{word}-shift-right")), SelectWordRight, text),
        KeyBinding::new("home", LineStart, text),
        KeyBinding::new("end", LineEnd, text),
        KeyBinding::new("shift-home", SelectLineStart, text),
        KeyBinding::new("shift-end", SelectLineEnd, text),
        KeyBinding::new("enter", Newline, text),
        KeyBinding::new("shift-enter", Newline, text),
        KeyBinding::new(key(format!("{p}-a")), text_input::SelectAll, text),
        KeyBinding::new(key(format!("{p}-c")), text_input::Copy, text),
        KeyBinding::new(key(format!("{p}-x")), text_input::Cut, text),
        KeyBinding::new(key(format!("{p}-v")), text_input::Paste, text),
        KeyBinding::new(key(format!("{p}-z")), Undo, text),
        KeyBinding::new(key(format!("{p}-shift-z")), Redo, text),
    ];
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-left", LineStart, text),
            KeyBinding::new("cmd-right", LineEnd, text),
            KeyBinding::new("cmd-shift-left", SelectLineStart, text),
            KeyBinding::new("cmd-shift-right", SelectLineEnd, text),
            KeyBinding::new("cmd-up", TextStart, text),
            KeyBinding::new("cmd-down", TextEnd, text),
            KeyBinding::new("ctrl-a", LineStart, text),
            KeyBinding::new("ctrl-e", LineEnd, text),
        ]);
    }
    bindings
}

/// What the window does for the Easel.
#[derive(Clone, Debug, PartialEq)]
pub enum EaselEvent {
    /// The document changed and was saved: the tab takes its title.
    Changed,
    /// Open Page on a capture: its address.
    OpenPage(String),
    /// The capture button.
    Capture,
}

/// A drag on the canvas, in Easel points.
#[derive(Clone, Debug)]
enum Drag {
    Move {
        id: String,
        start: CoreEaselRect,
        from: CoreEaselPoint,
    },
    Resize {
        id: String,
        handle: CoreEaselHandle,
        start: CoreEaselObject,
    },
    Create {
        kind: CoreEaselShapeKind,
        from: CoreEaselPoint,
        to: CoreEaselPoint,
    },
    Draw {
        points: Vec<CoreEaselPoint>,
    },
    /// Selecting text being typed.
    Select,
}

/// Text being typed in place of an object's.
struct Typing {
    id: String,
    text: String,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    goal_x: Option<Pixels>,
    undo: Vec<(String, Range<usize>)>,
    redo: Vec<(String, Range<usize>)>,
}

impl Typing {
    fn caret(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    fn anchor(&self) -> usize {
        if self.reversed { self.selection.end } else { self.selection.start }
    }

    fn select(&mut self, anchor: usize, caret: usize) {
        self.reversed = caret < anchor;
        self.selection = anchor.min(caret)..anchor.max(caret);
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text.grapheme_indices(true).rev().find_map(|(index, _)| (index < offset).then_some(index)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.text.len())
    }

    fn previous_word(&self, offset: usize) -> usize {
        self.text.unicode_word_indices().rev().find_map(|(index, _)| (index < offset).then_some(index)).unwrap_or(0)
    }

    fn next_word(&self, offset: usize) -> usize {
        self.text
            .unicode_word_indices()
            .find_map(|(index, word)| (index + word.len() > offset).then_some(index + word.len()))
            .unwrap_or(self.text.len())
    }
}

/// One line of a paragraph as it wraps: its text and where it starts and ends along the unwrapped line.
#[derive(Clone, Copy, Debug)]
struct Row {
    start: usize,
    end: usize,
    x0: Pixels,
    x1: Pixels,
}

struct Paragraph {
    /// Where the paragraph starts in the text.
    start: usize,
    line: WrappedLine,
    rows: Vec<Row>,
    top: Pixels,
}

/// A text box's lines, from the box's text origin.
struct TextLayout {
    paragraphs: Vec<Paragraph>,
    line_height: Pixels,
    /// How far the glyphs sit below where GPUI centers them in a line.
    shift: Pixels,
    width: Pixels,
    center: bool,
    height: Pixels,
}

impl TextLayout {
    fn row_x(&self, row: &Row) -> Pixels {
        if self.center { (self.width - (row.x1 - row.x0)) / 2. } else { px(0.) }
    }

    fn paragraph_of(&self, index: usize) -> usize {
        self.paragraphs.iter().rposition(|paragraph| paragraph.start <= index).unwrap_or(0)
    }

    /// Where the caret before `index` stands, from the text origin, and its row's top.
    fn position(&self, index: usize) -> Point<Pixels> {
        let Some(paragraph) = self.paragraphs.get(self.paragraph_of(index)) else { return Point::default() };
        let local = index.saturating_sub(paragraph.start).min(paragraph.line.len());
        let row_index =
            paragraph.rows.iter().position(|row| local < row.end).unwrap_or(paragraph.rows.len().saturating_sub(1));
        let row = paragraph.rows[row_index];
        let x = self.row_x(&row) + paragraph.line.unwrapped_layout.x_for_index(local) - row.x0;
        point(x, paragraph.top + self.line_height * row_index as f32)
    }

    /// The text index nearest a point from the text origin.
    fn index_at(&self, position: Point<Pixels>) -> usize {
        let Some(paragraph) =
            self.paragraphs.iter().rev().find(|paragraph| paragraph.top <= position.y).or(self.paragraphs.first())
        else {
            return 0;
        };
        let row_index = (((position.y - paragraph.top) / self.line_height).floor().max(0.) as usize)
            .min(paragraph.rows.len().saturating_sub(1));
        let row = paragraph.rows[row_index];
        let x = position.x - self.row_x(&row) + row.x0;
        let local = paragraph.line.unwrapped_layout.closest_index_for_x(x).clamp(row.start, row.end);
        paragraph.start + local
    }

    /// The rectangles a selection covers, from the text origin.
    fn selection_rects(&self, selection: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        for paragraph in &self.paragraphs {
            for (row_index, row) in paragraph.rows.iter().enumerate() {
                let (start, end) = (paragraph.start + row.start, paragraph.start + row.end);
                let from = selection.start.max(start);
                let to = selection.end.min(end);
                // The selection runs through a line's end when it goes on past it.
                let through = selection.end > end && selection.start <= end;
                if from > to || (from == to && !through) {
                    continue;
                }
                let x1 = self.row_x(row) + paragraph.line.unwrapped_layout.x_for_index(from - paragraph.start) - row.x0;
                let x2 = if through && row_index + 1 == paragraph.rows.len() {
                    self.width.max(x1 + px(4.))
                } else {
                    self.row_x(row) + paragraph.line.unwrapped_layout.x_for_index(to - paragraph.start) - row.x0
                };
                let y = paragraph.top + self.line_height * row_index as f32;
                rects.push(Bounds::new(point(x1, y), size((x2 - x1).max(px(1.)), self.line_height)));
            }
        }
        rects
    }

    fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let align = if self.center { TextAlign::Center } else { TextAlign::Left };
        for paragraph in &self.paragraphs {
            let at = origin + point(px(0.), paragraph.top + self.shift);
            let bounds = Bounds::new(at, size(self.width, self.line_height));
            paragraph.line.paint(at, self.line_height, align, Some(bounds), window, cx).ok();
        }
    }
}

fn rows_of(line: &WrappedLine) -> Vec<Row> {
    let layout = &line.unwrapped_layout;
    let mut rows = Vec::new();
    let (mut start, mut x0) = (0, px(0.));
    for boundary in line.wrap_boundaries.iter() {
        let glyph = &layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
        rows.push(Row { start, end: glyph.index, x0, x1: glyph.position.x });
        start = glyph.index;
        x0 = glyph.position.x;
    }
    rows.push(Row { start, end: layout.len, x0, x1: layout.width });
    rows
}

#[cfg(target_os = "macos")]
pub(crate) const MONO_FAMILY: &str = "SF Mono";
#[cfg(target_os = "windows")]
pub(crate) const MONO_FAMILY: &str = "Consolas";
#[cfg(target_os = "linux")]
pub(crate) const MONO_FAMILY: &str = "DejaVu Sans Mono";
#[cfg(target_os = "macos")]
const SERIF_FAMILY: &str = ".New York";
#[cfg(target_os = "windows")]
const SERIF_FAMILY: &str = "Georgia";
#[cfg(target_os = "linux")]
const SERIF_FAMILY: &str = "DejaVu Serif";

/// The Mac's serif and monospaced system faces are hidden from font lists, so they load from their files: New
/// York from the system, and SF Mono's weights from Terminal, as one variable file gives only its regular weight.
pub fn load_fonts(cx: &App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let system = std::path::Path::new("/System/Library/Fonts");
    let terminal = std::path::Path::new("/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts");
    let files = [
        system.join("NewYork.ttf"),
        system.join("NewYorkItalic.ttf"),
        terminal.join("SF-Mono-Regular.otf"),
        terminal.join("SF-Mono-Bold.otf"),
    ];
    let fonts: Vec<std::borrow::Cow<'static, [u8]>> =
        files.iter().filter_map(|path| std::fs::read(path).ok()).map(std::borrow::Cow::Owned).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::warn!("the Easel's fonts did not load: {error:#}");
    }
}

fn easel_font(font: CoreEaselFont, weight: CoreEaselFontWeight) -> Font {
    let family = match font {
        CoreEaselFont::Clean | CoreEaselFont::Hip => theme::ui_font_family(),
        CoreEaselFont::Mono => MONO_FAMILY,
        CoreEaselFont::Fancy => SERIF_FAMILY,
    };
    Font {
        weight: match weight {
            CoreEaselFontWeight::Regular => FontWeight::NORMAL,
            CoreEaselFontWeight::Bold => FontWeight::BOLD,
            // Core Text's heavy face reads as weight 780 and its black one as 810: 800 would pick black.
            CoreEaselFontWeight::Heavy => FontWeight(780.),
            CoreEaselFontWeight::Black => FontWeight::BLACK,
        },
        ..gpui::font(family)
    }
}

fn run(len: usize, font: Font, color: Hsla) -> TextRun {
    TextRun { len, font, color, background_color: None, underline: None, strikethrough: None }
}

/// A text box's lines `width` wide, at `scale` view points to an Easel point.
fn layout_text(
    text: &CoreEaselText,
    string: &str,
    width: Pixels,
    scale: f32,
    color: Hsla,
    marked: Option<&Range<usize>>,
    window: &Window,
) -> TextLayout {
    let metrics = core::font_metrics(text.font, text.style);
    let font_size = px((metrics.size as f32 * scale).max(1.));
    let font = easel_font(text.font, metrics.weight);
    let text_system = window.text_system().clone();
    let probe = text_system.shape_line("X".into(), font_size, &[run(1, font.clone(), color)], None);
    let natural = probe.ascent + probe.descent;
    let multiple = (metrics.line_height / 1.2) as f32;
    let line_height = natural * multiple;
    // The baseline sits at the ascent times the multiple; GPUI centers the glyphs in the line.
    let shift = probe.ascent * multiple - probe.ascent - (line_height - natural) / 2.;
    let mut paragraphs = Vec::new();
    let mut top = px(0.);
    let mut start = 0;
    for piece in string.split('\n') {
        let mut runs = vec![run(piece.len(), font.clone(), color)];
        // The text the input method composes is underlined.
        if let Some(marked) = marked {
            let local =
                marked.start.saturating_sub(start).min(piece.len())..marked.end.saturating_sub(start).min(piece.len());
            if !local.is_empty() {
                let underline = Some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false });
                runs = [
                    run(local.start, font.clone(), color),
                    TextRun { underline, ..run(local.len(), font.clone(), color) },
                    run(piece.len() - local.end, font.clone(), color),
                ]
                .into_iter()
                .filter(|run| run.len > 0)
                .collect();
            }
        }
        let line = text_system
            .shape_text(SharedString::from(piece.to_owned()), font_size, &runs, Some(width.max(px(1.))), None)
            .ok()
            .and_then(|mut lines| lines.pop())
            .unwrap_or_default();
        let rows = rows_of(&line);
        let height = line_height * rows.len() as f32;
        paragraphs.push(Paragraph { start, line, rows, top });
        top += height;
        start += piece.len() + 1;
    }
    TextLayout { paragraphs, line_height, shift, width, center: text.style != CoreEaselTextStyle::Body, height: top }
}

/// How tall a text box `width` Easel points wide is for its text, in Easel points.
fn measure(text: &CoreEaselText, width: f64, window: &Window) -> f64 {
    let string = if text.string.is_empty() { PLACEHOLDER } else { text.string.as_str() };
    let inner = px(((width - 2. * TEXT_INSET).max(1.)) as f32);
    let layout = layout_text(text, string, inner, 1., gpui::black(), None, window);
    let metrics = core::font_metrics(text.font, text.style);
    (f32::from(layout.height) as f64).ceil().max((metrics.size * metrics.line_height).ceil()) + 4.
}

fn color(rgb: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = gpui::rgb(rgb).into();
    color.a = alpha;
    color
}

/// The canvas behind everything.
fn background(dark: bool) -> Hsla {
    if dark { color(0x0e0e0f, 1.) } else { color(0xfefdfe, 1.) }
}

fn selection_color() -> Hsla {
    color(0x6cbad9, 1.)
}

/// The system's label color: what the tools and menus draw in.
fn label(dark: bool) -> Hsla {
    if dark { gpui::hsla(0., 0., 1., 0.85) } else { gpui::hsla(0., 0., 0., 0.85) }
}

fn ink(palette: CoreEaselPalette, dark: bool) -> Hsla {
    color(core::color_rgb(CoreEaselColor::Black, palette, dark), 1.)
}

fn stroke(width: f32) -> PathBuilder {
    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..StrokeOptions::default()
    }))
}

fn add_oval(path: &mut PathBuilder, rect: Bounds<Pixels>) {
    // Four Bézier quarters, as an oval is drawn.
    const K: f32 = 0.552_284_8;
    let (cx, cy) = (rect.center().x, rect.center().y);
    let (rx, ry) = (rect.size.width / 2., rect.size.height / 2.);
    path.move_to(point(cx + rx, cy));
    path.cubic_bezier_to(point(cx, cy + ry), point(cx + rx, cy + ry * K), point(cx + rx * K, cy + ry));
    path.cubic_bezier_to(point(cx - rx, cy), point(cx - rx * K, cy + ry), point(cx - rx, cy + ry * K));
    path.cubic_bezier_to(point(cx, cy - ry), point(cx - rx, cy - ry * K), point(cx - rx * K, cy - ry));
    path.cubic_bezier_to(point(cx + rx, cy), point(cx + rx * K, cy - ry), point(cx + rx, cy - ry * K));
    path.close();
}

fn add_rect(path: &mut PathBuilder, rect: Bounds<Pixels>) {
    path.move_to(rect.origin);
    path.line_to(rect.top_right());
    path.line_to(rect.bottom_right());
    path.line_to(rect.bottom_left());
    path.close();
}

/// A shape in `rect`, in view points.
fn paint_shape(
    shape: &CoreEaselShape,
    rect: Bounds<Pixels>,
    scale: f32,
    palette: CoreEaselPalette,
    dark: bool,
    window: &mut Window,
) {
    let fill_color = color(core::color_rgb(shape.color, palette, dark), 1.);
    let stroke_color = if shape.color == CoreEaselColor::White {
        if dark { gpui::hsla(0., 0., 1., 0.1) } else { gpui::hsla(0., 0., 0., 0.1) }
    } else {
        fill_color
    };
    let unit = |unit: CoreEaselPoint| {
        point(rect.origin.x + rect.size.width * unit.x as f32, rect.origin.y + rect.size.height * unit.y as f32)
    };
    let width = STROKE_WIDTH * scale;
    let mut outline = stroke(width);
    match shape.kind {
        CoreEaselShapeKind::Rectangle | CoreEaselShapeKind::Circle => {
            let mut area = PathBuilder::fill();
            if shape.kind == CoreEaselShapeKind::Rectangle {
                add_rect(&mut area, rect);
                add_rect(&mut outline, rect);
            } else {
                add_oval(&mut area, rect);
                add_oval(&mut outline, rect);
            }
            if let Ok(path) = area.build() {
                window.paint_path(path, Hsla { a: 0.75, ..fill_color });
            }
        }
        CoreEaselShapeKind::Freehand => {
            let Some(first) = shape.points.first() else { return };
            outline.move_to(unit(*first));
            for point in shape.points.iter().skip(1) {
                outline.line_to(unit(*point));
            }
        }
        CoreEaselShapeKind::Arrow => {
            let (start, end) = (unit(shape.arrow_start), unit(shape.arrow_end));
            outline.move_to(start);
            outline.line_to(end);
            let to_core =
                |point: Point<Pixels>| CoreEaselPoint { x: f32::from(point.x) as f64, y: f32::from(point.y) as f64 };
            for nub in core::arrow_head(to_core(start), to_core(end), scale as f64) {
                outline.move_to(point(px(nub.x as f32), px(nub.y as f32)));
                outline.line_to(end);
            }
        }
    }
    if let Ok(path) = outline.build() {
        window.paint_path(path, stroke_color);
    }
}

/// A picture filling the frame, cut to fit; a gray card while it loads.
fn paint_picture(
    image: Option<Arc<RenderImage>>,
    rect: Bounds<Pixels>,
    radius: Pixels,
    dark: bool,
    window: &mut Window,
) {
    let gray = if dark { gpui::hsla(0., 0., 0.41, 1.) } else { gpui::hsla(0., 0., 0., 0.1) };
    let Some(image) = image else {
        window.paint_quad(fill(rect, gray).corner_radii(radius));
        return;
    };
    let pixels = image.size(0);
    // Pictures keep two pixels a point.
    let (w, h) = (u32::from(pixels.width) as f32 / 2., u32::from(pixels.height) as f32 / 2.);
    if w <= 0. || h <= 0. {
        window.paint_quad(fill(rect, gray).corner_radii(radius));
        return;
    }
    let scale = (f32::from(rect.size.width) / w).max(f32::from(rect.size.height) / h);
    let drawn = size(px(w * scale), px(h * scale));
    let image_bounds = Bounds::new(rect.center() - point(drawn.width / 2., drawn.height / 2.), drawn);
    window.paint_image(rect, image_bounds, Corners::all(radius), image, 0, false).ok();
}

/// `text` shaped at most `width` wide, its end cut with an ellipsis.
fn truncated(
    text: &str,
    font_size: Pixels,
    font: &Font,
    color: Hsla,
    width: Pixels,
    window: &Window,
) -> gpui::ShapedLine {
    let text_system = window.text_system().clone();
    let shape = |text: String| {
        let len = text.len();
        text_system.shape_line(SharedString::from(text), font_size, &[run(len, font.clone(), color)], None)
    };
    let whole = shape(text.to_owned());
    if whole.width <= width {
        return whole;
    }
    let mut ends: Vec<usize> = text.grapheme_indices(true).map(|(index, _)| index).collect();
    while let Some(end) = ends.pop() {
        let line = shape(format!("{}…", text[..end].trim_end()));
        if line.width <= width {
            return line;
        }
    }
    shape("…".to_owned())
}

pub struct EaselView {
    pub easel_id: String,
    store: Rc<RefCell<EaselStore>>,
    editor: Option<EaselEditor>,
    /// The editor's size, which the window sets.
    pub size: gpui::Size<Pixels>,
    focus: FocusHandle,
    text_focus: FocusHandle,
    scroll: ScrollHandle,
    /// Where the canvas's top left was last painted, in the window.
    origin: Point<Pixels>,
    drag: Option<Drag>,
    /// The document while a drag or typing changes it, before the change is saved.
    live: Option<CoreEaselDocument>,
    /// Alignment guides: vertical lines at x, horizontal ones at y, in Easel points.
    guides: (Vec<f64>, Vec<f64>),
    /// The capture under the pointer, and where the pointer is in Easel points.
    hovered: Option<String>,
    pointer: Option<CoreEaselPoint>,
    typing: Option<Typing>,
    /// A new Easel's title waits selected for typing until the first edit.
    offers_title: bool,
    images: HashMap<String, Option<Arc<RenderImage>>>,
    images_revision: u64,
    /// The text being typed as last laid out, and where its text origin was painted in the window.
    typing_layout: Option<(Rc<TextLayout>, Point<Pixels>)>,
}

impl EventEmitter<EaselEvent> for EaselView {}

impl Focusable for EaselView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        if self.typing.is_some() { self.text_focus.clone() } else { self.focus.clone() }
    }
}

impl EaselView {
    pub fn new(easel_id: String, store: Rc<RefCell<EaselStore>>, cx: &mut Context<Self>) -> Self {
        let document = store.borrow_mut().document(&easel_id);
        let offers_title = document.as_ref().is_some_and(|document| {
            document.objects.len() == 1
                && document.created_at == document.modified_at
                && easels::now() - document.created_at < 10.
        });
        let images_revision = store.borrow().revision;
        Self {
            easel_id,
            store,
            editor: document.map(EaselEditor::new),
            size: size(px(800.), px(600.)),
            focus: cx.focus_handle(),
            text_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            origin: Point::default(),
            drag: None,
            live: None,
            guides: (Vec::new(), Vec::new()),
            hovered: None,
            pointer: None,
            typing: None,
            offers_title,
            images: HashMap::new(),
            images_revision,
            typing_layout: None,
        }
    }

    pub fn title(&self) -> Option<String> {
        self.editor.as_ref().map(|editor| easels::title(&editor.document))
    }

    /// Whether the keyboard is in the Easel.
    pub fn contains_focus(&self, window: &Window) -> bool {
        self.focus.is_focused(window) || self.text_focus.is_focused(window)
    }

    /// Gives the canvas the keyboard. A new Easel's title waits selected for typing until the first edit.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            return;
        }
        if self.offers_title
            && self.typing.is_none()
            && let Some(id) = self
                .editor
                .as_ref()
                .and_then(|editor| easels::title_object(&editor.document))
                .map(|object| object.id.clone())
        {
            self.begin_typing(&id, true, window, cx);
            return;
        }
        if self.typing.is_some() {
            window.focus(&self.text_focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }

    /// The Easel changed elsewhere, as in another window or the sidebar's rename: shows the stored copy.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(newer) = self.store.borrow_mut().document(&self.easel_id) else { return };
        if let Some(editor) = &mut self.editor
            && editor.document != newer
        {
            editor.replace_document(newer);
            if let Some(typing) = &self.typing
                && editor::object(&editor.document, &typing.id).is_none()
            {
                self.typing = None;
            }
            cx.notify();
        }
    }

    /// Sets the title's text, as a rename of the tab's row does.
    pub fn set_title(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self
            .editor
            .as_ref()
            .and_then(|editor| easels::title_object(&editor.document))
            .map(|object| object.id.clone())
        else {
            return;
        };
        if self.typing.as_ref().is_some_and(|typing| typing.id == id) {
            self.end_typing(false, window, cx);
        }
        if let Some(editor) = &mut self.editor {
            editor.set_text(title, &id);
        }
        self.saved(cx);
    }

    fn scale(&self) -> f32 {
        f32::from(self.size.width).max(1.) / core::easel_width() as f32
    }

    fn document(&self) -> Option<&CoreEaselDocument> {
        self.live.as_ref().or(self.editor.as_ref().map(|editor| &editor.document))
    }

    fn view_rect(&self, frame: CoreEaselRect) -> Bounds<Pixels> {
        let scale = self.scale();
        Bounds::new(
            point(px(frame.x as f32 * scale), px(frame.y as f32 * scale)),
            size(px(frame.width as f32 * scale), px(frame.height as f32 * scale)),
        )
    }

    fn document_point(&self, position: Point<Pixels>) -> CoreEaselPoint {
        let local = position - self.origin;
        let scale = self.scale();
        CoreEaselPoint { x: (f32::from(local.x) / scale) as f64, y: (f32::from(local.y) / scale) as f64 }
    }

    /// Saves the document after a change and tells the window.
    fn saved(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            self.offers_title = false;
            self.store.borrow_mut().save(&editor.document);
            cx.emit(EaselEvent::Changed);
        }
        cx.notify();
    }

    fn measure_with(window: &Window) -> impl Fn(&CoreEaselText, f64) -> f64 + '_ {
        move |text, width| measure(text, width, window)
    }

    fn image(&mut self, name: &str) -> Option<Arc<RenderImage>> {
        let revision = self.store.borrow().revision;
        if revision != self.images_revision {
            // A live capture may have written a new picture under the same name.
            self.images_revision = revision;
            self.images.retain(|_, image| image.is_some());
        }
        if let Some(image) = self.images.get(name) {
            return image.clone();
        }
        let data = self.store.borrow_mut().image_data(name, &self.easel_id);
        let image = data.and_then(|data| crate::ui::favicons::decode(&data));
        self.images.insert(name.to_owned(), image.clone());
        image
    }

    fn set_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        self.end_typing(true, window, cx);
        if tool == Tool::Image {
            self.choose_images(window, cx);
            if let Some(editor) = &mut self.editor {
                editor.tool = Tool::Pointer;
            }
            cx.notify();
            return;
        }
        if let Some(editor) = &mut self.editor {
            editor.tool = tool;
            if tool != Tool::Pointer {
                editor.selected = None;
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn hit(&self, point: CoreEaselPoint) -> Option<String> {
        let document = &self.editor.as_ref()?.document;
        core::hit(point, &document.objects, (8. / self.scale()) as f64).map(str::to_owned)
    }

    fn handle_points(&self, object: &CoreEaselObject) -> Vec<(CoreEaselHandle, CoreEaselPoint)> {
        let frame = object.frame;
        if let Some(shape) = editor::shape_of(object)
            && shape.kind == CoreEaselShapeKind::Arrow
        {
            return vec![
                (CoreEaselHandle::ArrowStart, frame.point(shape.arrow_start)),
                (CoreEaselHandle::ArrowEnd, frame.point(shape.arrow_end)),
            ];
        }
        let pad = (4. / self.scale()) as f64;
        let edge = frame.inset(-pad, -pad);
        vec![
            (CoreEaselHandle::TopLeft, CoreEaselPoint { x: edge.x, y: edge.y }),
            (CoreEaselHandle::TopRight, CoreEaselPoint { x: edge.max_x(), y: edge.y }),
            (CoreEaselHandle::BottomLeft, CoreEaselPoint { x: edge.x, y: edge.max_y() }),
            (CoreEaselHandle::BottomRight, CoreEaselPoint { x: edge.max_x(), y: edge.max_y() }),
        ]
    }

    fn handle_at(&self, point: CoreEaselPoint, object: &CoreEaselObject) -> Option<CoreEaselHandle> {
        let reach = (7. / self.scale()) as f64;
        self.handle_points(object)
            .into_iter()
            .find(|(_, at)| (at.x - point.x).hypot(at.y - point.y) <= reach)
            .map(|(handle, _)| handle)
    }

    /// The open arrow's place on a capture, in Easel points; `None` on a capture too small for it.
    fn capture_open_rect(&self, frame: CoreEaselRect) -> Option<CoreEaselRect> {
        let rect = self.view_rect(frame);
        let (width, height) = (f32::from(rect.size.width), f32::from(rect.size.height));
        if width <= 80. || height <= 50. {
            return None;
        }
        let scale = self.scale();
        let (x, y) = (f32::from(rect.right()) - 35., f32::from(rect.bottom()) - 42. + 6.5);
        Some(CoreEaselRect {
            x: (x / scale) as f64,
            y: (y / scale) as f64,
            width: (23. / scale) as f64,
            height: (23. / scale) as f64,
        })
    }

    fn cursor(&self) -> CursorStyle {
        let (Some(editor), Some(point)) = (&self.editor, self.pointer) else { return CursorStyle::Arrow };
        match editor.tool {
            Tool::Pointer => {
                if let Some(selected) = editor.selected_object()
                    && self.handle_at(point, selected).is_some()
                {
                    return CursorStyle::Crosshair;
                }
                match self.hit(point).and_then(|id| editor::object(&editor.document, &id).cloned()) {
                    Some(object) => {
                        if editor::capture_of(&object).is_some()
                            && self.capture_open_rect(object.frame).is_some_and(|open| open.contains(point))
                        {
                            CursorStyle::PointingHand
                        } else {
                            CursorStyle::OpenHand
                        }
                    }
                    None => CursorStyle::Arrow,
                }
            }
            Tool::Text => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        }
    }

    // MARK: Pointer

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let point = self.document_point(event.position);
        // A click in the text being typed places the caret there.
        if let Some(typing) = &self.typing
            && let Some(object) = self.document().and_then(|document| editor::object(document, &typing.id))
            && object.frame.contains(point)
        {
            self.typing_click(event, window, cx);
            return;
        }
        self.end_typing(true, window, cx);
        window.focus(&self.focus, cx);
        let Some(editor) = &mut self.editor else { return };
        match editor.tool {
            Tool::Pointer => {
                let hit = self.hit(point);
                let editor = self.editor.as_mut().expect("checked");
                if event.click_count == 2
                    && let Some(id) = hit.clone()
                    && editor::object(&editor.document, &id).and_then(editor::text_of).is_some()
                {
                    self.begin_typing(&id, false, window, cx);
                    return;
                }
                if let Some(selected) = editor.selected_object().cloned()
                    && let Some(handle) = self.handle_at(point, &selected)
                {
                    self.drag = Some(Drag::Resize { id: selected.id.clone(), handle, start: selected });
                    cx.notify();
                    return;
                }
                let editor = self.editor.as_mut().expect("checked");
                match hit.and_then(|id| editor::object(&editor.document, &id).cloned()) {
                    Some(object) => {
                        editor.selected = Some(object.id.clone());
                        if event.click_count == 1
                            && let Some(capture) = editor::capture_of(&object)
                            && self.capture_open_rect(object.frame).is_some_and(|open| open.contains(point))
                        {
                            cx.emit(EaselEvent::OpenPage(capture.url_string.clone()));
                            cx.notify();
                            return;
                        }
                        self.drag = Some(Drag::Move { id: object.id.clone(), start: object.frame, from: point });
                    }
                    None => editor.selected = None,
                }
            }
            Tool::Text => {
                let id = editor.insert_text(point, "");
                editor.tool = Tool::Pointer;
                self.saved(cx);
                self.begin_typing(&id, false, window, cx);
                return;
            }
            Tool::Freehand => self.drag = Some(Drag::Draw { points: vec![point] }),
            Tool::Arrow | Tool::Circle | Tool::Rectangle => {
                let kind = editor.tool.shape_kind().unwrap_or(CoreEaselShapeKind::Rectangle);
                self.drag = Some(Drag::Create { kind, from: point, to: point });
            }
            Tool::Image => {}
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let point = self.document_point(event.position);
        self.pointer = Some(point);
        if event.pressed_button != Some(MouseButton::Left) || self.drag.is_none() {
            if self.drag.is_some() {
                self.finish_drag(event.modifiers.shift, window, cx);
            }
            let hovered = self.hit(point).filter(|id| {
                self.editor
                    .as_ref()
                    .and_then(|editor| editor::object(&editor.document, id))
                    .and_then(editor::capture_of)
                    .is_some()
            });
            if hovered != self.hovered {
                self.hovered = hovered;
            }
            cx.notify();
            return;
        }
        let Some(editor) = &self.editor else { return };
        let scale = self.scale() as f64;
        match self.drag.clone() {
            Some(Drag::Move { id, start, from }) => {
                let mut frame = start.offset(point.x - from.x, point.y - from.y);
                self.guides = (Vec::new(), Vec::new());
                if editor.document.uses_alignment_guides && !event.modifiers.platform {
                    let others: Vec<CoreEaselRect> = editor
                        .document
                        .objects
                        .iter()
                        .filter(|object| object.id != id)
                        .map(|object| object.frame)
                        .collect();
                    let snap = core::snap_offset(frame, others, 6. / scale);
                    frame = frame.offset(snap.offset.x, snap.offset.y);
                    self.guides = (snap.verticals, snap.horizontals);
                }
                self.set_live(&id, |object| object.frame = frame);
            }
            Some(Drag::Resize { id, handle, start }) => {
                if let Some(shape) = editor::shape_of(&start)
                    && shape.kind == CoreEaselShapeKind::Arrow
                    && matches!(handle, CoreEaselHandle::ArrowStart | CoreEaselHandle::ArrowEnd)
                {
                    let moved = core::moved_arrow(start.frame, shape.clone(), handle, point);
                    self.set_live(&id, |object| {
                        object.frame = moved.frame;
                        object.content = CoreEaselContent::Shape { shape: moved.shape };
                    });
                } else {
                    let keeps_aspect = event.modifiers.shift || editor::file_name(&start).is_some();
                    let mut frame = core::resized_frame(start.frame, handle, point, keeps_aspect);
                    if let Some(text) = editor::text_of(&start) {
                        frame.height = measure(text, frame.width, window);
                        frame.y = start.frame.y;
                    }
                    self.set_live(&id, |object| object.frame = frame);
                }
            }
            Some(Drag::Create { kind, from, .. }) => self.drag = Some(Drag::Create { kind, from, to: point }),
            Some(Drag::Draw { mut points }) => {
                points.push(point);
                self.drag = Some(Drag::Draw { points });
            }
            Some(Drag::Select) => self.typing_drag(event.position),
            None => {}
        }
        cx.notify();
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_drag(event.modifiers.shift, window, cx);
    }

    fn finish_drag(&mut self, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        self.guides = (Vec::new(), Vec::new());
        let live = self.live.take();
        let Some(editor) = &mut self.editor else { return };
        let changed = match drag {
            Drag::Move { id, start, .. } => match live.as_ref().and_then(|document| editor::object(document, &id)) {
                Some(object) if object.frame != start => {
                    editor.set_frame(object.frame, &id, "Move");
                    true
                }
                _ => false,
            },
            Drag::Resize { id, .. } => match live.as_ref().and_then(|document| editor::object(document, &id)) {
                Some(object) => {
                    editor.replace_object(object.clone(), "Resize");
                    true
                }
                None => false,
            },
            Drag::Create { kind, from, to } => {
                editor.insert_shape(kind, from, to, shift);
                editor.tool = Tool::Pointer;
                true
            }
            // The pen stays on for the next stroke.
            Drag::Draw { points } => editor.insert_drawing(points).is_some(),
            Drag::Select => false,
        };
        if changed {
            self.saved(cx);
        }
        let _ = window;
        cx.notify();
    }

    fn set_live(&mut self, id: &str, body: impl FnOnce(&mut CoreEaselObject)) {
        let Some(editor) = &self.editor else { return };
        let mut document = self.live.take().unwrap_or_else(|| editor.document.clone());
        if let Some(object) = document.objects.iter_mut().find(|object| object.id == id) {
            body(object);
        }
        self.live = Some(document);
    }

    // MARK: Keys

    fn nudge(&mut self, dx: f64, dy: f64, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        let Some(object) = editor.selected_object().cloned() else { return };
        editor.set_frame(object.frame.offset(dx, dy), &object.id, "Move");
        self.saved(cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typing.is_some() {
            self.end_typing(true, window, cx);
            return;
        }
        let Some(editor) = &mut self.editor else { return };
        if editor.tool != Tool::Pointer {
            editor.tool = Tool::Pointer;
        } else {
            editor.selected = None;
        }
        cx.notify();
    }

    fn undo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(typing) = &mut self.typing {
            let (from, to) =
                if redo { (&mut typing.redo, &mut typing.undo) } else { (&mut typing.undo, &mut typing.redo) };
            if let Some((text, selection)) = from.pop() {
                to.push((std::mem::replace(&mut typing.text, text), typing.selection.clone()));
                typing.selection = selection;
                typing.marked = None;
                self.typing_changed(window, cx);
                return;
            }
            self.end_typing(true, window, cx);
        }
        let Some(editor) = &mut self.editor else { return };
        let done = if redo { editor.redo() } else { editor.undo() };
        if done {
            self.saved(cx);
        }
    }

    fn delete_selection(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        if editor.selected.is_some() {
            editor.delete_selection();
            self.saved(cx);
        }
    }

    // MARK: Typing

    /// Typing in a text box, in place of its drawing; `select_all` selects its text, else the caret waits at its end.
    pub fn begin_typing(&mut self, id: &str, select_all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        let Some(object) = editor::object(&editor.document, id).cloned() else { return };
        let Some(text) = editor::text_of(&object).cloned() else { return };
        if self.typing.is_some() {
            self.end_typing(true, window, cx);
        }
        let editor = self.editor.as_mut().expect("checked");
        editor.selected = Some(id.to_owned());
        let end = text.string.len();
        self.typing = Some(Typing {
            id: id.to_owned(),
            text: text.string,
            selection: if select_all { 0..end } else { end..end },
            reversed: false,
            marked: None,
            goal_x: None,
            undo: Vec::new(),
            redo: Vec::new(),
        });
        window.focus(&self.text_focus, cx);
        cx.notify();
    }

    /// Typing ends: the whole edit becomes one step of the Easel's undo; an emptied box goes, unless it is the title.
    fn end_typing(&mut self, commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = self.typing.take() else { return };
        self.live = None;
        self.typing_layout = None;
        if commit && let Some(editor) = &mut self.editor {
            let before = editor.document.clone();
            editor.commit_text(&typing.id, &typing.text, &Self::measure_with(window));
            if editor.document != before {
                self.saved(cx);
            }
        }
        if self.text_focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Keeps the text being typed, as the editor goes or the app quits: its box keeps the height it grew to.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        let Some(typing) = self.typing.take() else { return };
        let height = self
            .live
            .take()
            .and_then(|document| editor::object(&document, &typing.id).map(|object| object.frame.height));
        self.typing_layout = None;
        if let Some(editor) = &mut self.editor {
            let before = editor.document.clone();
            let fallback =
                editor::object(&before, &typing.id).map_or(editor::empty_text_height(), |object| object.frame.height);
            editor.commit_text(&typing.id, &typing.text, &|_, _| height.unwrap_or(fallback));
            if editor.document != before {
                self.saved(cx);
            }
        }
    }

    /// The text changed while typing: its box grows to its lines.
    fn typing_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = &self.typing else { return };
        let (id, string) = (typing.id.clone(), typing.text.clone());
        self.offers_title = false;
        let Some(object) = self.document().and_then(|document| editor::object(document, &id)).cloned() else { return };
        let Some(mut text) = editor::text_of(&object).cloned() else { return };
        text.string = string;
        let height = measure(&text, object.frame.width, window);
        self.set_live(&id, |object| {
            object.content = CoreEaselContent::Text { text };
            object.frame.height = height;
        });
        cx.notify();
    }

    fn typing_edit(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(typing) = &mut self.typing else { return };
        let range = range.or(typing.marked.clone()).unwrap_or(typing.selection.clone());
        let coalesce = new_text.chars().count() == 1 && range.is_empty() && !new_text.contains(char::is_whitespace);
        if !coalesce || typing.undo.is_empty() {
            typing.undo.push((typing.text.clone(), typing.selection.clone()));
            typing.redo.clear();
        }
        typing.text.replace_range(range.clone(), new_text);
        let caret = range.start + new_text.len();
        typing.select(caret, caret);
        typing.marked = None;
        typing.goal_x = None;
        self.typing_changed(window, cx);
    }

    fn typing_move(&mut self, to: impl FnOnce(&Typing) -> usize, extend: bool, cx: &mut Context<Self>) {
        let Some(typing) = &mut self.typing else { return };
        let caret = to(typing);
        let anchor = if extend { typing.anchor() } else { caret };
        typing.select(anchor, caret);
        typing.goal_x = None;
        cx.notify();
    }

    fn typing_horizontal(&mut self, forward: bool, extend: bool, cx: &mut Context<Self>) {
        let Some(typing) = &mut self.typing else { return };
        if !extend && !typing.selection.is_empty() {
            let caret = if forward { typing.selection.end } else { typing.selection.start };
            typing.select(caret, caret);
            cx.notify();
            return;
        }
        self.typing_move(
            |typing| {
                if forward { typing.next_boundary(typing.caret()) } else { typing.previous_boundary(typing.caret()) }
            },
            extend,
            cx,
        );
    }

    fn typing_vertical(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        let Some((layout, _)) = self.typing_layout.clone() else { return };
        let Some(typing) = &mut self.typing else { return };
        let position = layout.position(typing.caret());
        let x = *typing.goal_x.get_or_insert(position.x);
        let y = position.y + layout.line_height / 2. + if down { layout.line_height } else { -layout.line_height };
        let caret = if y < px(0.) {
            0
        } else if y > layout.height {
            typing.text.len()
        } else {
            layout.index_at(point(x, y))
        };
        let anchor = if extend { typing.anchor() } else { caret };
        let goal = typing.goal_x;
        typing.select(anchor, caret);
        typing.goal_x = goal;
        cx.notify();
    }

    fn typing_line_edge(&mut self, end: bool, extend: bool, cx: &mut Context<Self>) {
        let Some((layout, _)) = self.typing_layout.clone() else { return };
        self.typing_move(
            |typing| {
                let caret = typing.caret();
                let paragraph = &layout.paragraphs[layout.paragraph_of(caret)];
                let local = caret - paragraph.start;
                let row = paragraph
                    .rows
                    .iter()
                    .find(|row| local < row.end)
                    .or(paragraph.rows.last())
                    .copied()
                    .unwrap_or(Row { start: 0, end: 0, x0: px(0.), x1: px(0.) });
                let is_last = paragraph.rows.last().is_some_and(|last| last.start == row.start);
                // A wrapped line's end stands before its trailing space.
                let row_end = if is_last {
                    row.end
                } else {
                    let text = &typing.text[paragraph.start + row.start..paragraph.start + row.end];
                    row.start + text.trim_end().len()
                };
                paragraph.start + if end { row_end } else { row.start }
            },
            extend,
            cx,
        );
    }

    fn typing_delete(&mut self, backward: bool, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = &self.typing else { return };
        let range = if !typing.selection.is_empty() {
            typing.selection.clone()
        } else if backward {
            let start =
                if word { typing.previous_word(typing.caret()) } else { typing.previous_boundary(typing.caret()) };
            start..typing.caret()
        } else {
            typing.caret()..typing.next_boundary(typing.caret())
        };
        if range.is_empty() {
            return;
        }
        self.typing_edit(Some(range), "", window, cx);
    }

    fn typing_click(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((layout, origin)) = self.typing_layout.clone() else { return };
        let Some(typing) = &mut self.typing else { return };
        let index = layout.index_at(event.position - origin);
        match event.click_count {
            2 => {
                let word = typing
                    .text
                    .split_word_bound_indices()
                    .find(|(start, word)| *start <= index && index < start + word.len())
                    .map(|(start, word)| start..start + word.len())
                    .unwrap_or(index..index);
                typing.select(word.start, word.end);
            }
            3 => {
                let paragraph = &layout.paragraphs[layout.paragraph_of(index)];
                typing.select(paragraph.start, paragraph.start + paragraph.line.len());
            }
            _ => {
                let anchor = if event.modifiers.shift { typing.anchor() } else { index };
                typing.select(anchor, index);
            }
        }
        typing.goal_x = None;
        self.drag = Some(Drag::Select);
        window.focus(&self.text_focus, cx);
        cx.notify();
    }

    fn typing_drag(&mut self, position: Point<Pixels>) {
        let Some((layout, origin)) = self.typing_layout.clone() else { return };
        let Some(typing) = &mut self.typing else { return };
        let index = layout.index_at(position - origin);
        let anchor = typing.anchor();
        typing.select(anchor, index);
    }

    fn step_text_style(&mut self, larger: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editor.as_ref().and_then(|editor| editor.selected.clone()) else { return };
        let was_typing = self.typing.as_ref().is_some_and(|typing| typing.id == id);
        self.end_typing(true, window, cx);
        if let Some(editor) = &mut self.editor
            && editor.step_text_style(&id, larger, &Self::measure_with(window))
        {
            self.saved(cx);
        }
        if was_typing {
            self.begin_typing(&id, false, window, cx);
        }
    }

    fn cycle_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editor.as_ref().and_then(|editor| editor.selected.clone()) else { return };
        let was_typing = self.typing.as_ref().is_some_and(|typing| typing.id == id);
        self.end_typing(true, window, cx);
        if let Some(editor) = &mut self.editor {
            editor.cycle_font(&id, &Self::measure_with(window));
            self.saved(cx);
        }
        if was_typing {
            self.begin_typing(&id, false, window, cx);
        }
    }

    // MARK: Copy and paste

    fn copy(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(typing) = &self.typing {
            if typing.selection.is_empty() {
                return;
            }
            let text = typing.text[typing.selection.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            if cut {
                self.typing_edit(None, "", window, cx);
            }
            return;
        }
        let Some(editor) = &self.editor else { return };
        let Some(object) = editor.selected_object().cloned() else { return };
        // The object travels as a one-object Easel in the stored format, with where its picture is.
        let carrier = CoreEaselDocument { objects: vec![object.clone()], ..editor.document.clone() };
        let Some(json) = core::easel_document_write(carrier).and_then(|bytes| String::from_utf8(bytes.0).ok()) else {
            return;
        };
        let metadata = serde_json::json!({ "easelObject": json, "easel": self.easel_id });
        let text = editor::text_of(&object).map(|text| text.string.clone()).unwrap_or_default();
        let mut entries = vec![ClipboardEntry::String(gpui::ClipboardString::new(text).with_json_metadata(metadata))];
        if let Some(name) = editor::file_name(&object)
            && let Some(data) = self.store.borrow_mut().image_data(name, &self.easel_id)
        {
            entries.push(ClipboardEntry::Image(gpui::Image::from_bytes(gpui::ImageFormat::Png, data.to_vec())));
        }
        cx.write_to_clipboard(ClipboardItem { entries });
        if cut {
            self.delete_selection(cx);
        }
    }

    fn paste(&mut self, at: Option<CoreEaselPoint>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.typing.is_some() && at.is_none() {
            if let Some(text) = item.text() {
                self.typing_edit(None, &text, window, cx);
            }
            return;
        }
        self.end_typing(true, window, cx);
        let center = at.unwrap_or_else(|| self.visible_center());
        // An object copied from an Easel.
        for entry in item.entries() {
            if let ClipboardEntry::String(string) = entry
                && let Some(metadata) = string.metadata_json::<serde_json::Value>()
                && let Some(json) = metadata.get("easelObject").and_then(|value| value.as_str())
                && let Some(carrier) = core::easel_document_read(openarc_core::bytes::Bytes(json.as_bytes().to_vec()))
            {
                let source = metadata.get("easel").and_then(|value| value.as_str()).unwrap_or_default().to_owned();
                for mut object in carrier.objects {
                    object.id = crate::session::new_id();
                    object.frame.x = center.x - object.frame.width / 2.;
                    object.frame.y = center.y - object.frame.height / 2.;
                    if let Some(name) = editor::file_name(&object).map(str::to_owned) {
                        let data = self.store.borrow_mut().image_data(&name, &source);
                        if let Some(data) = data {
                            let copied = self.store.borrow_mut().add_image(data.to_vec(), &self.easel_id, "png");
                            match &mut object.content {
                                CoreEaselContent::Image { image } => image.file_name = copied,
                                CoreEaselContent::Capture { capture } => capture.file_name = copied,
                                _ => {}
                            }
                        }
                    }
                    if let CoreEaselContent::Text { text } = &mut object.content {
                        text.is_title = false;
                    }
                    if let Some(editor) = &mut self.editor {
                        editor.insert(object, true);
                    }
                }
                self.saved(cx);
                return;
            }
        }
        let pictures: Vec<Vec<u8>> = item
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image.bytes.clone()),
                _ => None,
            })
            .collect();
        if self.insert_pictures(pictures, center, cx) {
            return;
        }
        if let Some(text) = item.text().map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
            && let Some(editor) = &mut self.editor
        {
            let id = editor.insert_text(CoreEaselPoint { x: center.x - 150., y: center.y }, &text);
            editor.fit_text_height(&id, &Self::measure_with(window));
            self.saved(cx);
        }
    }

    /// Pictures join the Easel at `center`, 20 points apart, at most 2400 pixels on their long side. Returns
    /// whether any did.
    fn insert_pictures(&mut self, pictures: Vec<Vec<u8>>, center: CoreEaselPoint, cx: &mut Context<Self>) -> bool {
        let mut offset = 0.;
        let mut any = false;
        for data in pictures {
            let Ok(image) = image::load_from_memory(&data) else { continue };
            let image = if image.width().max(image.height()) > 2400 { image.thumbnail(2400, 2400) } else { image };
            let mut png = Vec::new();
            if image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_err() {
                continue;
            }
            let name = self.store.borrow_mut().add_image(png, &self.easel_id, "png");
            let size = CoreEaselSize { width: image.width() as f64 / 2., height: image.height() as f64 / 2. };
            if let Some(editor) = &mut self.editor {
                editor.insert_image(name, size, CoreEaselPoint { x: center.x + offset, y: center.y + offset });
            }
            offset += 20.;
            any = true;
        }
        if any {
            self.saved(cx);
        }
        any
    }

    fn choose_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let center = self.visible_center();
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let pictures: Vec<Vec<u8>> = paths.iter().filter_map(|path| std::fs::read(path).ok()).collect();
            this.update(cx, |this, cx| this.insert_pictures(pictures, center, cx)).ok();
        })
        .detach();
    }

    fn visible_center(&self) -> CoreEaselPoint {
        let scale = self.scale();
        let offset = -f32::from(self.scroll.offset().y);
        CoreEaselPoint {
            x: (f32::from(self.size.width) / 2. / scale) as f64,
            y: ((offset + f32::from(self.size.height) / 2.) / scale) as f64,
        }
    }

    // MARK: Menus

    fn show_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        self.end_typing(true, window, cx);
        let point = self.document_point(event.position);
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let Some(editor) = &mut self.editor else { return };
        let hit =
            core::hit(point, &editor.document.objects, (8. / (f32::from(self.size.width).max(1.) / 1000.)) as f64)
                .map(str::to_owned);
        editor.selected = hit.clone();
        cx.notify();
        let can_paste = cx.read_from_clipboard().is_some_and(|item| !item.entries().is_empty());
        let mut items: Vec<(MenuItem, MenuChoice)> = Vec::new();
        match hit.as_deref().and_then(|id| editor::object(&editor.document, id)).cloned() {
            Some(object) => {
                if let Some(capture) = editor::capture_of(&object) {
                    items.push((MenuItem::new("Open Page", true), MenuChoice::OpenPage(capture.url_string.clone())));
                    items.push((
                        MenuItem::new("Copy Page Link", true),
                        MenuChoice::CopyLink(capture.url_string.clone()),
                    ));
                    let mut live = MenuItem::new("Update from the Page", true);
                    live.checked = capture.is_live;
                    items.push((live, MenuChoice::Live(!capture.is_live)));
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                if editor::text_of(&object).is_some_and(|text| !text.is_title) {
                    items.push((MenuItem::new("Use as Easel Title", true), MenuChoice::MakeTitle));
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                items.push((MenuItem::new("Bring to Front", true), MenuChoice::BringToFront));
                items.push((MenuItem::new("Send to Back", true), MenuChoice::SendToBack));
                items.push((MenuItem::new("Delete", true), MenuChoice::Delete));
                items.push((MenuItem::separator(), MenuChoice::None));
                items.push((MenuItem::new("Cut", true), MenuChoice::Cut));
                items.push((MenuItem::new("Copy", true), MenuChoice::Copy));
                items.push((MenuItem::new("Paste", can_paste), MenuChoice::Paste(None)));
                items.push((MenuItem::separator(), MenuChoice::None));
                items.push((MenuItem::new("Duplicate", true), MenuChoice::Duplicate));
            }
            None => {
                items.push((MenuItem::new("Paste", can_paste), MenuChoice::Paste(Some(point))));
                items.push((MenuItem::separator(), MenuChoice::None));
                items.push((MenuItem::new("Color Palette", true), MenuChoice::None));
                for (palette, title) in [(CoreEaselPalette::Vibrant, "Vibrant"), (CoreEaselPalette::Chill, "Chill")] {
                    let mut item = MenuItem::new(title, true).nested(1);
                    item.checked = editor.document.palette == palette;
                    items.push((item, MenuChoice::Palette(palette)));
                }
                let mut guides = MenuItem::new("Use Alignment Guides", true);
                guides.checked = editor.document.uses_alignment_guides;
                items.push((guides, MenuChoice::Guides(!editor.document.uses_alignment_guides)));
            }
        }
        let target = hit;
        let position = event.position;
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(position, &menu) else { return };
            let choice = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| this.apply_menu(choice, target.as_deref(), window, cx)).ok();
        })
        .detach();
    }

    fn apply_menu(&mut self, choice: MenuChoice, target: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        let id = target.unwrap_or_default();
        match choice {
            MenuChoice::None => return,
            MenuChoice::OpenPage(url) => {
                cx.emit(EaselEvent::OpenPage(url));
                return;
            }
            MenuChoice::CopyLink(url) => {
                cx.write_to_clipboard(ClipboardItem::new_string(url));
                return;
            }
            MenuChoice::Live(live) => editor.set_live(live, id),
            MenuChoice::MakeTitle => editor.make_title(id),
            MenuChoice::BringToFront => editor.bring_to_front(id),
            MenuChoice::SendToBack => editor.send_to_back(id),
            MenuChoice::Delete => {
                editor.selected = Some(id.to_owned());
                editor.delete_selection();
            }
            MenuChoice::Cut => return self.copy(true, window, cx),
            MenuChoice::Copy => return self.copy(false, window, cx),
            MenuChoice::Paste(at) => return self.paste(at.or(Some(self.visible_center())), window, cx),
            MenuChoice::Duplicate => {
                editor.duplicate_selection();
            }
            MenuChoice::Palette(palette) => editor.set_palette(palette),
            MenuChoice::Guides(uses) => editor.set_uses_alignment_guides(uses),
        }
        self.saved(cx);
    }

    fn show_share_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        // Drawing the Easel into a picture needs the text drawn off screen, which the shell cannot do yet.
        let items = [
            MenuItem::new("Share via…", false),
            MenuItem::new("Save as Image…", false),
            MenuItem::new("Copy as Image", false),
        ];
        cx.spawn_in(window, async move |_, _| {
            anchor.show(position, &items);
        })
        .detach();
    }

    // MARK: Painting

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.origin = bounds.origin;
        let Some(document) = self.document().cloned() else { return };
        let dark = Theme::for_window(window).dark;
        let scale = self.scale();
        let origin = bounds.origin;
        let typing_id = self.typing.as_ref().map(|typing| typing.id.clone());
        let selected = self.editor.as_ref().and_then(|editor| editor.selected.clone());
        let ink = ink(document.palette, dark);
        for object in &document.objects {
            if typing_id.as_deref() == Some(object.id.as_str()) {
                continue;
            }
            let rect = self.view_rect(object.frame) + origin;
            match &object.content {
                CoreEaselContent::Shape { shape } => paint_shape(shape, rect, scale, document.palette, dark, window),
                CoreEaselContent::Text { text } => {
                    let hint = text.string.is_empty() && selected.as_deref() == Some(object.id.as_str());
                    if text.string.is_empty() && !hint {
                        continue;
                    }
                    let string = if hint { PLACEHOLDER } else { text.string.as_str() };
                    let color = if hint { Hsla { a: 0.35, ..ink } } else { ink };
                    let inset = px(TEXT_INSET as f32 * scale);
                    let layout = layout_text(
                        text,
                        string,
                        (rect.size.width - inset * 2.).max(px(1.)),
                        scale,
                        color,
                        None,
                        window,
                    );
                    layout.paint(rect.origin + point(inset, px(0.)), window, cx);
                }
                CoreEaselContent::Image { image } => {
                    let picture = self.image(&image.file_name);
                    paint_picture(picture, rect, px(0.), dark, window);
                }
                CoreEaselContent::Capture { capture } => {
                    let picture = self.image(&capture.file_name);
                    let radius = px(CARD_RADIUS * scale);
                    paint_picture(picture, rect, radius, dark, window);
                    let edge = if dark { gpui::hsla(0., 0., 0.41, 1.) } else { gpui::hsla(0., 0., 0., 0.1) };
                    window.paint_quad(gpui::outline(rect, edge, gpui::BorderStyle::Solid).corner_radii(radius));
                }
                // A link card (from main): its picture, if it has one, in the card's frame for now.
                CoreEaselContent::Link { link } => {
                    let radius = px(CARD_RADIUS * scale);
                    if let Some(file_name) = &link.file_name {
                        paint_picture(self.image(file_name), rect, radius, dark, window);
                    }
                    let edge = if dark { gpui::hsla(0., 0., 0.41, 1.) } else { gpui::hsla(0., 0., 0., 0.1) };
                    window.paint_quad(gpui::outline(rect, edge, gpui::BorderStyle::Solid).corner_radii(radius));
                }
            }
        }
        for object in &document.objects {
            if let Some(capture) = editor::capture_of(object) {
                let rect = self.view_rect(object.frame) + origin;
                self.paint_capture_chrome(
                    capture,
                    rect,
                    self.hovered.as_deref() == Some(object.id.as_str()),
                    dark,
                    window,
                    cx,
                );
            }
        }
        self.paint_guides(bounds, window);
        self.paint_pending(&document, origin, dark, window);
        if let Some(typing) = &self.typing
            && let Some(object) = editor::object(&document, &typing.id)
            && let Some(text) = editor::text_of(object)
        {
            self.paint_typing(object.frame, text, ink, origin, window, cx);
        }
        if matches!(self.drag, None | Some(Drag::Select))
            && let Some(object) = selected.as_deref().and_then(|id| editor::object(&document, id))
        {
            self.paint_selection(object, origin, dark, window);
        }
        if self.typing.is_some() {
            let handler = ElementInputHandler::new(bounds, cx.entity());
            window.handle_input(&self.text_focus, handler, cx);
        }
    }

    fn paint_typing(
        &mut self,
        frame: CoreEaselRect,
        text: &CoreEaselText,
        ink: Hsla,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(typing) = &self.typing else { return };
        let scale = self.scale();
        let rect = self.view_rect(frame) + origin;
        let inset = px(TEXT_INSET as f32 * scale);
        let width = (rect.size.width - inset * 2.).max(px(10.));
        let layout = Rc::new(layout_text(text, &typing.text, width, scale, ink, typing.marked.as_ref(), window));
        let text_origin = rect.origin + point(inset, px(0.));
        let active = window.is_window_active() && self.text_focus.is_focused(window);
        if !typing.selection.is_empty() {
            let selection: Hsla = if active {
                if Theme::for_window(window).dark {
                    gpui::rgba(0x3f638bff).into()
                } else {
                    gpui::rgba(0xb3d7ffff).into()
                }
            } else if Theme::for_window(window).dark {
                gpui::rgb(0x464646).into()
            } else {
                gpui::rgb(0xdcdcdc).into()
            };
            for rect in layout.selection_rects(&typing.selection) {
                window.paint_quad(fill(rect + text_origin, selection));
            }
        }
        layout.paint(text_origin, window, cx);
        if active && typing.selection.is_empty() {
            let at = layout.position(typing.caret());
            let height = layout.line_height;
            window.paint_quad(fill(Bounds::new(text_origin + at, size(px(2.), height)), Hsla::from(selection_color())));
        }
        self.typing_layout = Some((layout, text_origin));
    }

    fn paint_selection(&self, object: &CoreEaselObject, origin: Point<Pixels>, dark: bool, window: &mut Window) {
        let tint = selection_color();
        let scale = self.scale();
        if editor::shape_of(object).is_none_or(|shape| shape.kind != CoreEaselShapeKind::Arrow) {
            // A 2 pt line along a box 4 pt out from the object, its corners 6 pt round.
            let rect = (self.view_rect(object.frame) + origin).dilate(px(5.));
            window.paint_quad(gpui::quad(
                rect,
                px(7.),
                gpui::transparent_black(),
                px(2.),
                tint,
                gpui::BorderStyle::Solid,
            ));
        }
        for (_, at) in self.handle_points(object) {
            let center = origin + point(px(at.x as f32 * scale), px(at.y as f32 * scale));
            let dot = Bounds::new(center - point(px(4.25), px(4.25)), size(px(8.5), px(8.5)));
            window.paint_quad(gpui::quad(dot, px(4.25), background(dark), px(1.5), tint, gpui::BorderStyle::Solid));
        }
    }

    fn paint_guides(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let (verticals, horizontals) = &self.guides;
        if verticals.is_empty() && horizontals.is_empty() {
            return;
        }
        let scale = self.scale();
        let mut path = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(4.)]);
        for x in verticals {
            let x = bounds.origin.x + px(*x as f32 * scale);
            path.move_to(point(x, bounds.top()));
            path.line_to(point(x, bounds.bottom()));
        }
        for y in horizontals {
            let y = bounds.origin.y + px(*y as f32 * scale);
            path.move_to(point(bounds.left(), y));
            path.line_to(point(bounds.right(), y));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, selection_color());
        }
    }

    fn paint_pending(&self, document: &CoreEaselDocument, origin: Point<Pixels>, dark: bool, window: &mut Window) {
        let scale = self.scale();
        match &self.drag {
            Some(Drag::Create { kind, from, to }) => {
                let rect = CoreEaselRect {
                    x: from.x.min(to.x),
                    y: from.y.min(to.y),
                    width: (to.x - from.x).abs(),
                    height: (to.y - from.y).abs(),
                };
                let mut shape = CoreEaselShape {
                    kind: *kind,
                    color: core::default_color(*kind),
                    points: Vec::new(),
                    arrow_start: CoreEaselPoint { x: 0., y: 0. },
                    arrow_end: CoreEaselPoint { x: 1., y: 1. },
                };
                if *kind == CoreEaselShapeKind::Arrow {
                    shape.arrow_start = CoreEaselPoint {
                        x: if from.x <= to.x { 0. } else { 1. },
                        y: if from.y <= to.y { 0. } else { 1. },
                    };
                    shape.arrow_end = CoreEaselPoint { x: 1. - shape.arrow_start.x, y: 1. - shape.arrow_start.y };
                }
                paint_shape(&shape, self.view_rect(rect) + origin, scale, document.palette, dark, window);
            }
            Some(Drag::Draw { points }) => {
                let Some(first) = points.first() else { return };
                let at = |p: &CoreEaselPoint| origin + point(px(p.x as f32 * scale), px(p.y as f32 * scale));
                let mut path = stroke(STROKE_WIDTH * scale);
                path.move_to(at(first));
                for p in points.iter().skip(1) {
                    path.line_to(at(p));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink(document.palette, dark));
                }
            }
            _ => {}
        }
    }

    /// The page's name and an open arrow along the bottom of a hovered capture; a live one shows a badge.
    fn paint_capture_chrome(
        &self,
        capture: &CoreEaselCapture,
        rect: Bounds<Pixels>,
        hovered: bool,
        dark: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let ui = |weight: FontWeight| Font { weight, ..gpui::font(theme::ui_font_family()) };
        if capture.is_live {
            let badge = truncated("Live", px(10.), &ui(FontWeight::SEMIBOLD), gpui::white(), px(200.), window);
            let pill = Bounds::new(rect.origin + point(px(8.), px(8.)), size(badge.width + px(12.), px(18.)));
            window.paint_quad(fill(pill, gpui::hsla(0., 0.62, 0.525, 0.9)).corner_radii(px(9.)));
            badge.paint(pill.origin + point(px(6.), px(0.)), px(18.), TextAlign::Left, None, window, cx).ok();
        }
        if !hovered || rect.size.width <= px(80.) || rect.size.height <= px(50.) {
            return;
        }
        let bar =
            Bounds::new(point(rect.left() + px(6.), rect.bottom() - px(42.)), size(rect.size.width - px(12.), px(36.)));
        let bar_color: Hsla = if dark { gpui::rgb(0x252832).into() } else { gpui::white() };
        window.paint_quad(fill(bar, bar_color).corner_radii(px(8.)));
        let title = if capture.title.is_empty() { &capture.url_string } else { &capture.title };
        let line = truncated(title, px(13.), &ui(FontWeight::NORMAL), label(dark), bar.size.width - px(50.), window);
        line.paint(bar.origin + point(px(12.), px(9.)), px(18.), TextAlign::Left, None, window, cx).ok();
        let open = Bounds::new(point(bar.right() - px(29.), bar.top() + px(6.5)), size(px(23.), px(23.)));
        let open_fill = if dark { gpui::hsla(0., 0., 0.96, 0.11) } else { gpui::hsla(0., 0., 0.035, 0.07) };
        window.paint_quad(fill(open, open_fill).corner_radii(px(5.)));
        let arrow = symbol("arrow.up.forward", 10., Weight::Semibold);
        let arrow_bounds =
            Bounds::new(open.center() - point(arrow.size.width / 2., arrow.size.height / 2.), arrow.size);
        window.paint_svg(arrow_bounds, arrow.path, None, gpui::TransformationMatrix::unit(), label(dark), cx).ok();
    }

    // MARK: Elements

    fn render_toolbar(&self, dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let tool = self.editor.as_ref().map_or(Tool::Pointer, |editor| editor.tool);
        let mut panel = panel("browser.easel.toolbar", dark)
            .role(Role::Toolbar)
            .aria_label("Easel Tools")
            .left(px(PANEL_INSET))
            .w(px(Tool::ALL.len() as f32 * TOOL_PITCH + 51.));
        // The panel's edge takes no room in AppKit; here its children sit inside it.
        let mut x = 3.;
        for candidate in Tool::ALL {
            let title = candidate.title();
            let tooltip = candidate.key().map_or(title.to_owned(), |key| format!("{title} ({})", key.to_uppercase()));
            let shows_key = candidate == tool && candidate == Tool::Freehand;
            panel = panel.child(
                tool_button(
                    format!("browser.easel.tool.{}", candidate.name()),
                    candidate.symbol(),
                    &tooltip,
                    candidate == tool,
                    dark,
                )
                .left(px(x))
                .when(shows_key, |button| {
                    button.child(
                        div()
                            .absolute()
                            .left(px(24.))
                            .top(px(2.))
                            .text_size(px(9.))
                            .line_height(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(label(dark))
                            .child("p"),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| this.set_tool(candidate, window, cx))),
            );
            x += TOOL_PITCH;
        }
        let divider = if dark { gpui::hsla(0., 0., 1., 0.12) } else { gpui::hsla(0., 0., 0., 0.1) };
        panel.child(div().absolute().left(px(x + 1.)).top(px(9.)).w(px(1.)).h(px(24.)).bg(divider)).child(
            tool_button(
                "browser.easel.capture".to_owned(),
                "plus.rectangle.on.rectangle",
                "Capture Part of a Page",
                false,
                dark,
            )
            .left(px(x + 5.))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(EaselEvent::Capture))),
        )
    }

    fn render_share(&self, dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        panel("browser.easel.share-panel", dark).right(px(PANEL_INSET)).w(px(PANEL_HEIGHT)).child(
            tool_button("browser.easel.share".to_owned(), "person.crop.circle.badge.plus", "Share", false, dark)
                .left(px(3.))
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    let position = event.position();
                    this.show_share_menu(position, window, cx);
                })),
        )
    }

    /// Two rows of palette colors above a selected shape; the shape's own has a check.
    fn render_color_picker(
        &self,
        object: &CoreEaselObject,
        palette: CoreEaselPalette,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = editor::shape_of(object).map(|shape| shape.color);
        let (width, height) = (24. + 6. * DOT_PITCH - (DOT_PITCH - DOT), 20. + 2. * DOT_PITCH - (DOT_PITCH - DOT));
        let rect = self.view_rect(object.frame);
        let mut x = f32::from(rect.center().x) - width / 2.;
        let mut y = f32::from(rect.top()) - 10. - height;
        if y < 4. {
            y = f32::from(rect.bottom()) + 10.;
        }
        x = x.min((f32::from(self.size.width) - width - 4.).max(4.)).max(4.);
        let mut picker = div()
            .id("browser.easel.color-picker")
            .role(Role::Group)
            .aria_label("Color")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .rounded(px(8.))
            .bg(if dark { gpui::black() } else { gpui::white() })
            .when(!dark, |picker| picker.border_1().border_color(gpui::hsla(0., 0., 0., 0.08)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (row, colors) in core::PICKER_ROWS.iter().enumerate() {
            let row_width = colors.len() as f32 * DOT_PITCH - (DOT_PITCH - DOT);
            let start = (width - row_width) / 2.;
            for (column, choice) in colors.iter().copied().enumerate() {
                let fill_color = color(core::color_rgb(choice, palette, dark), 1.);
                let light = {
                    let rgba = gpui::Rgba::from(fill_color);
                    0.299 * rgba.r + 0.587 * rgba.g + 0.114 * rgba.b > 0.6
                };
                let check = (current == Some(choice)).then(|| {
                    let mark = symbol("checkmark", 8., Weight::Bold);
                    svg().path(mark.path).w(mark.size.width).h(mark.size.height).text_color(if light {
                        gpui::black()
                    } else {
                        gpui::white()
                    })
                });
                let ringed = matches!(choice, CoreEaselColor::White | CoreEaselColor::Black);
                picker = picker.child(
                    div()
                        .id(SharedString::from(format!("browser.easel.color.{column}.{row}")))
                        .absolute()
                        // The picker's border takes no room in AppKit; here it is inside the panel.
                        .left(px(start + column as f32 * DOT_PITCH - if dark { 0. } else { 1. }))
                        .top(px(10. + row as f32 * DOT_PITCH - if dark { 0. } else { 1. }))
                        .size(px(DOT))
                        .rounded_full()
                        .bg(fill_color)
                        .when(ringed, |dot| dot.border_1().border_color(gpui::hsla(0., 0., 0.5, 0.4)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(check)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let Some(editor) = &mut this.editor else { return };
                                let Some(id) = editor.selected.clone() else { return };
                                editor.set_color(choice, &id);
                                this.saved(cx);
                            }),
                        ),
                );
            }
        }
        picker
    }

    /// +, Aa and − left of selected text: larger style, next font, smaller style.
    fn render_text_menu(
        &self,
        object: &CoreEaselObject,
        text: &CoreEaselText,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rect = self.view_rect(object.frame);
        let x = (f32::from(rect.left()) - 10. - 28.).max(4.);
        let y = f32::from(rect.top()) - 4.;
        let can_grow = core::step_style(text.style, true).is_some();
        let can_shrink = core::step_style(text.style, false).is_some();
        let tint = label(dark);
        let dim = Hsla { a: tint.a * 0.3, ..tint };
        let glyph = |name: &str, enabled: bool| {
            let mark = symbol(name, 13., Weight::Regular);
            svg().path(mark.path).w(mark.size.width).h(mark.size.height).text_color(if enabled { tint } else { dim })
        };
        let button = |id: &'static str, title: &'static str, top: f32| {
            div()
                .id(id)
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(title)
                .absolute()
                .left(px(0.))
                .top(px(top))
                .w(px(28.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
        };
        div()
            .id("browser.easel.text-menu")
            .role(Role::Group)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(28.))
            .h(px(84.))
            .rounded(px(6.))
            .bg(if dark { gpui::black() } else { gpui::white() })
            .when(!dark, |menu| menu.border_1().border_color(gpui::hsla(0., 0., 0., 0.08)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(button("browser.easel.text.larger", "Larger Text", 2.).child(glyph("plus", can_grow)).on_click(
                cx.listener(move |this, _, window, cx| {
                    if can_grow {
                        this.step_text_style(true, window, cx);
                    }
                }),
            ))
            .child(
                button("browser.easel.text.font", "Change Font", 29.)
                    .text_size(px(13.))
                    .font_family(SERIF_FAMILY)
                    .text_color(tint)
                    .child("Aa")
                    .on_click(cx.listener(|this, _, window, cx| this.cycle_font(window, cx))),
            )
            .child(
                button("browser.easel.text.smaller", "Smaller Text", 56.).child(glyph("minus", can_shrink)).on_click(
                    cx.listener(move |this, _, window, cx| {
                        if can_shrink {
                            this.step_text_style(false, window, cx);
                        }
                    }),
                ),
            )
    }

    fn render_missing(&self, dark: bool) -> gpui::AnyElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .text_color(if dark { gpui::hsla(0., 0., 1., 0.55) } else { gpui::hsla(0., 0., 0., 0.5) })
            .child("This Easel's drawing is on another Mac.")
            .into_any_element()
    }
}

#[derive(Clone, Debug)]
enum MenuChoice {
    None,
    OpenPage(String),
    CopyLink(String),
    Live(bool),
    MakeTitle,
    BringToFront,
    SendToBack,
    Delete,
    Cut,
    Copy,
    Paste(Option<CoreEaselPoint>),
    Duplicate,
    Palette(CoreEaselPalette),
    Guides(bool),
}

/// A floating panel at the bottom of the Easel: white, or black in dark mode, with a faint edge and shadow.
fn panel(id: &'static str, dark: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .accessibility_id(id)
        .absolute()
        .bottom(px(PANEL_INSET))
        .h(px(PANEL_HEIGHT))
        .rounded(px(12.))
        .bg(if dark { gpui::black() } else { gpui::white() })
        .border_1()
        .border_color(if dark { gpui::hsla(0., 0., 1., 0.06) } else { gpui::hsla(0., 0., 0., 0.06) })
        .when(!dark, |panel| {
            panel.shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.08),
                offset: point(px(0.), px(1.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
                inset: false,
            }])
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A tool's button: its symbol on a fill that shows it selected, hovered or pressed.
fn tool_button(id: String, symbol_name: &str, title: &str, selected: bool, dark: bool) -> gpui::Stateful<gpui::Div> {
    let glyph = symbol(symbol_name, 15., Weight::Medium);
    let (selected_fill, hover, pressed) = if dark {
        (gpui::hsla(0., 0., 40. / 255., 1.), gpui::hsla(0., 0., 1., 0.08), gpui::hsla(0., 0., 1., 0.22))
    } else {
        (gpui::hsla(0., 0., 0., 0.07), gpui::hsla(0., 0., 0., 0.04), gpui::hsla(0., 0., 0., 0.12))
    };
    div()
        .id(SharedString::from(id.clone()))
        .role(Role::Button)
        .accessibility_id(SharedString::from(id))
        .aria_label(SharedString::from(title.to_owned()))
        .absolute()
        .top(px(3.))
        .size(px(36.))
        .rounded(px(8.))
        .when(selected, |button| button.bg(selected_fill))
        .when(!selected, |button| button.hover(move |style| style.bg(hover)))
        .active(move |style| style.bg(pressed))
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(label(dark)))
}

impl EntityInputHandler for EaselView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = &self.typing.as_ref()?.text;
        let range = utf16_to_byte(text, range_utf16.start)..utf16_to_byte(text, range_utf16.end);
        actual_range.replace(byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end));
        Some(text[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let typing = self.typing.as_ref()?;
        Some(UTF16Selection {
            range: byte_to_utf16(&typing.text, typing.selection.start)
                ..byte_to_utf16(&typing.text, typing.selection.end),
            reversed: typing.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let typing = self.typing.as_ref()?;
        typing
            .marked
            .as_ref()
            .map(|range| byte_to_utf16(&typing.text, range.start)..byte_to_utf16(&typing.text, range.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(typing) = &mut self.typing {
            typing.marked = None;
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(typing) = &self.typing else { return };
        let range =
            range_utf16.map(|range| utf16_to_byte(&typing.text, range.start)..utf16_to_byte(&typing.text, range.end));
        let new_text = new_text.replace('\r', "\n");
        self.typing_edit(range, &new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(typing) = &mut self.typing else { return };
        let range = range_utf16
            .map(|range| utf16_to_byte(&typing.text, range.start)..utf16_to_byte(&typing.text, range.end))
            .or(typing.marked.clone())
            .unwrap_or(typing.selection.clone());
        typing.text.replace_range(range.clone(), new_text);
        typing.marked = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let selected = new_selected_range_utf16
            .map(|selected| {
                range.start + utf16_to_byte(new_text, selected.start)
                    ..range.start + utf16_to_byte(new_text, selected.end)
            })
            .unwrap_or(range.start + new_text.len()..range.start + new_text.len());
        typing.select(selected.start, selected.end);
        self.typing_changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let typing = self.typing.as_ref()?;
        let (layout, origin) = self.typing_layout.as_ref()?;
        let start = utf16_to_byte(&typing.text, range_utf16.start);
        Some(Bounds::new(*origin + layout.position(start), size(px(1.), layout.line_height)))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let typing = self.typing.as_ref()?;
        let (layout, origin) = self.typing_layout.as_ref()?;
        Some(byte_to_utf16(&typing.text, layout.index_at(position - *origin)))
    }
}

impl Render for EaselView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = Theme::for_window(window).dark;
        let root = div()
            .id("browser.easel")
            .role(Role::Group)
            .accessibility_id("browser.easel")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(background(dark))
            .font_family(theme::ui_font_family());
        let Some(editor) = &self.editor else {
            return root.child(self.render_missing(dark));
        };
        let scale = self.scale();
        let bottom = easels::content_bottom(self.document().unwrap_or(&editor.document)) + BOTTOM_ROOM;
        let height = px(bottom as f32 * scale).max(self.size.height);
        let selected = self.drag.is_none().then(|| editor.selected_object().cloned()).flatten();
        let palette = editor.document.palette;
        let picker = selected
            .as_ref()
            .filter(|object| editor::shape_of(object).is_some())
            .map(|object| self.render_color_picker(object, palette, dark, cx).into_any_element());
        let text_menu = selected.as_ref().and_then(|object| {
            editor::text_of(object).map(|text| self.render_text_menu(object, text, dark, cx).into_any_element())
        });
        let typing = self.typing.is_some();
        let entity = cx.entity();
        root.key_context(if typing { TEXT_CONTEXT } else { CANVAS_CONTEXT })
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &DeleteObject, _, cx| this.delete_selection(cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.cancel(window, cx)))
            .on_action(cx.listener(|this, _: &BeginTyping, window, cx| {
                let Some(object) = this.editor.as_ref().and_then(|editor| editor.selected_object().cloned()) else {
                    return;
                };
                if editor::text_of(&object).is_some() {
                    this.begin_typing(&object.id, false, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NudgeLeft, _, cx| this.nudge(-1., 0., cx)))
            .on_action(cx.listener(|this, _: &NudgeRight, _, cx| this.nudge(1., 0., cx)))
            .on_action(cx.listener(|this, _: &NudgeUp, _, cx| this.nudge(0., -1., cx)))
            .on_action(cx.listener(|this, _: &NudgeDown, _, cx| this.nudge(0., 1., cx)))
            .on_action(cx.listener(|this, _: &NudgeLeftFar, _, cx| this.nudge(-10., 0., cx)))
            .on_action(cx.listener(|this, _: &NudgeRightFar, _, cx| this.nudge(10., 0., cx)))
            .on_action(cx.listener(|this, _: &NudgeUpFar, _, cx| this.nudge(0., -10., cx)))
            .on_action(cx.listener(|this, _: &NudgeDownFar, _, cx| this.nudge(0., 10., cx)))
            .on_action(cx.listener(|this, _: &PickPointer, window, cx| this.set_tool(Tool::Pointer, window, cx)))
            .on_action(cx.listener(|this, _: &PickText, window, cx| this.set_tool(Tool::Text, window, cx)))
            .on_action(cx.listener(|this, _: &PickCircle, window, cx| this.set_tool(Tool::Circle, window, cx)))
            .on_action(cx.listener(|this, _: &PickRectangle, window, cx| this.set_tool(Tool::Rectangle, window, cx)))
            .on_action(cx.listener(|this, _: &PickArrow, window, cx| this.set_tool(Tool::Arrow, window, cx)))
            .on_action(cx.listener(|this, _: &PickPen, window, cx| this.set_tool(Tool::Freehand, window, cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(false, window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.undo(true, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Copy, window, cx| this.copy(false, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Cut, window, cx| this.copy(true, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Paste, window, cx| this.paste(None, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::SelectAll, _, cx| {
                this.typing_move(|_| 0, false, cx);
                this.typing_move(|typing| typing.text.len(), true, cx);
            }))
            .on_action(cx.listener(|this, _: &Backspace, window, cx| this.typing_delete(true, false, window, cx)))
            .on_action(
                cx.listener(|this, _: &DeleteWordBackward, window, cx| this.typing_delete(true, true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Delete, window, cx| this.typing_delete(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &Left, _, cx| this.typing_horizontal(false, false, cx)))
            .on_action(cx.listener(|this, _: &Right, _, cx| this.typing_horizontal(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.typing_horizontal(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.typing_horizontal(true, true, cx)))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.typing_vertical(false, false, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.typing_vertical(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.typing_vertical(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.typing_vertical(true, true, cx)))
            .on_action(
                cx.listener(|this, _: &WordLeft, _, cx| this.typing_move(|t| t.previous_word(t.caret()), false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &WordRight, _, cx| this.typing_move(|t| t.next_word(t.caret()), false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectWordLeft, _, cx| {
                    this.typing_move(|t| t.previous_word(t.caret()), true, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &SelectWordRight, _, cx| this.typing_move(|t| t.next_word(t.caret()), true, cx)),
            )
            .on_action(cx.listener(|this, _: &LineStart, _, cx| this.typing_line_edge(false, false, cx)))
            .on_action(cx.listener(|this, _: &LineEnd, _, cx| this.typing_line_edge(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectLineStart, _, cx| this.typing_line_edge(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectLineEnd, _, cx| this.typing_line_edge(true, true, cx)))
            .on_action(cx.listener(|this, _: &TextStart, _, cx| this.typing_move(|_| 0, false, cx)))
            .on_action(cx.listener(|this, _: &TextEnd, _, cx| this.typing_move(|t| t.text.len(), false, cx)))
            .on_action(cx.listener(|this, _: &Newline, window, cx| this.typing_edit(None, "\n", window, cx)))
            .child(
                div()
                    .id("browser.easel.scroll")
                    .absolute()
                    .inset_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .id("browser.easel.canvas")
                            .role(Role::Group)
                            .accessibility_id("browser.easel.canvas")
                            .aria_label("Easel Canvas")
                            .relative()
                            .w_full()
                            .h(height)
                            .cursor(self.cursor())
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.show_menu(event, window, cx);
                                }),
                            )
                            .on_mouse_move(cx.listener(Self::mouse_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                                let pictures: Vec<Vec<u8>> =
                                    paths.paths().iter().filter_map(|path| std::fs::read(path).ok()).collect();
                                let center = this.pointer.unwrap_or_else(|| this.visible_center());
                                this.insert_pictures(pictures, center, cx);
                            }))
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, (), window, cx| {
                                        entity.update(cx, |this, cx| this.paint(bounds, window, cx));
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .when(typing, |content| {
                                content.child(div().absolute().size(px(1.)).track_focus(&self.text_focus))
                            })
                            .children(picker)
                            .children(text_menu),
                    ),
            )
            .child(self.render_toolbar(dark, cx))
            .child(self.render_share(dark, cx))
    }
}

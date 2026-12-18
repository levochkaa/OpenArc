//! An Easel over its tab's page, as the AppKit interface's `BrowserEaselView`: the canvas scrolls down the page at
//! a width of 1000 Easel points scaled to the view, the tools float at the bottom leading corner and Share at the
//! bottom trailing one. Shapes, pen strokes, text, pictures and page captures; selection with corner handles, moving
//! with alignment guides, resizing, the color picker above a selected shape and the text menu beside selected text,
//! typing in place with formats and lists, text shrunk to its frame, several objects selected together, link cards
//! with their live pages, pinch zoom, the object and canvas menus, undo, copy and paste. Every change is saved at
//! once.

use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::{Arc, OnceLock},
};

use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, Corners, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, ExternalPaths, FocusHandle, Focusable, Font, FontStyle, FontWeight, Hsla, KeyBinding, LineCap,
    LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PathStyle, PinchEvent, Pixels,
    Point, RenderImage, Role, ScrollHandle, SharedString, StrikethroughStyle, StrokeOptions, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, canvas, div, fill, point, prelude::*, px, size, svg,
};
use openarc_core::easels::{
    self as core, CoreEaselCapture, CoreEaselColor, CoreEaselContent, CoreEaselDocument, CoreEaselFont,
    CoreEaselFontWeight, CoreEaselHandle, CoreEaselLink, CoreEaselObject, CoreEaselPalette, CoreEaselPoint,
    CoreEaselRect, CoreEaselShape, CoreEaselShapeKind, CoreEaselSize, CoreEaselText, CoreEaselTextFormat,
    CoreEaselTextFormatKind, CoreEaselTextStyle,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::ui::settings::ts;
use crate::{
    easels::{
        self, EaselStore,
        editor::{self, EaselEditor, Tool},
    },
    engine::{PageEngine, PageId},
    notes::document::{byte_to_utf16, utf16_to_byte},
    platform::PageSurface,
    ui::{
        settings::strings::t,
        symbols::{Weight, symbol},
        text_input, text_services,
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
        Bold,
        Italic,
        Underline,
        Strikethrough,
        LinkText,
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

/// An empty text object's prompt.
fn placeholder() -> &'static str {
    ts("browser.easel.text_placeholder")
}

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
        KeyBinding::new(key(format!("{p}-a")), text_input::SelectAll, canvas),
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
        KeyBinding::new(key(format!("{p}-b")), Bold, text),
        KeyBinding::new(key(format!("{p}-i")), Italic, text),
        KeyBinding::new(key(format!("{p}-u")), Underline, text),
        KeyBinding::new(key(format!("{p}-shift-x")), Strikethrough, text),
        KeyBinding::new(key(format!("{p}-k")), LinkText, text),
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
    /// A link card's or a text link's address, to open in a new tab.
    OpenLink(String),
    /// Share View-Only Link…: the window publishes the Easel's link.
    ShareLink(String),
}

/// A drag on the canvas, in Easel points.
#[derive(Clone, Debug)]
enum Drag {
    Move {
        id: String,
        start: CoreEaselRect,
        from: CoreEaselPoint,
    },
    /// Several selected objects, each from its own frame.
    MoveGroup {
        starts: Vec<(String, CoreEaselRect)>,
        from: CoreEaselPoint,
    },
    /// A rectangle drawn over the canvas selects what it touches, added to `base`.
    Marquee {
        from: CoreEaselPoint,
        to: CoreEaselPoint,
        base: Vec<String>,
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
    /// Bold, italic, underlined, struck-through and linked parts, in UTF-16 units.
    formats: Vec<CoreEaselTextFormat>,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    goal_x: Option<Pixels>,
    undo: Vec<TypingState>,
    redo: Vec<TypingState>,
}

/// The text being typed as one step of its undo had it.
struct TypingState {
    text: String,
    formats: Vec<CoreEaselTextFormat>,
    selection: Range<usize>,
}

impl Typing {
    fn state(&self) -> TypingState {
        TypingState { text: self.text.clone(), formats: self.formats.clone(), selection: self.selection.clone() }
    }

    /// A range of the text in UTF-16 units, as formats count.
    fn utf16(&self, range: &Range<usize>) -> (u32, u32) {
        let start = byte_to_utf16(&self.text, range.start);
        (start as u32, (byte_to_utf16(&self.text, range.end) - start) as u32)
    }

    fn utf16_len(&self) -> u32 {
        byte_to_utf16(&self.text, self.text.len()) as u32
    }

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

/// The faces Hip, Fancy and Mono are set in, shipped with the app: their files and family names.
const BUNDLED_FONTS: [(&[&str], &str); 3] = [
    (&["Inter.ttf"], "Inter"),
    (&["EBGaramond.ttf"], "EB Garamond"),
    (&["SpaceMono-Regular.ttf", "SpaceMono-Bold.ttf"], "Space Mono"),
];

/// Which of Inter, EB Garamond and Space Mono loaded; the system's faces stand in for a missing one.
static BUNDLED: OnceLock<[bool; 3]> = OnceLock::new();

/// Where the app keeps its fonts: the bundle's Resources on macOS, `fonts` beside the program elsewhere, and the
/// source tree's for a build run in place.
pub(crate) fn font_directories() -> Vec<std::path::PathBuf> {
    let mut directories = Vec::new();
    if let Ok(program) = std::env::current_exe() {
        if let Some(contents) =
            program.ancestors().find(|folder| folder.file_name().is_some_and(|name| name == "Contents"))
        {
            directories.push(contents.join("Resources"));
        }
        if let Some(folder) = program.parent() {
            directories.push(folder.join("fonts"));
        }
    }
    directories.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Sources/Browser/Resources/Fonts"));
    directories
}

/// Loads the faces the Easel's text is set in. Inter, EB Garamond and Space Mono come with the app. The Mac's serif
/// and monospaced system faces, which stand in when those are missing, are hidden from font lists, so they load from
/// their files: New York from the system, and SF Mono's weights from Terminal, as one variable file gives only its
/// regular weight.
pub fn load_fonts(cx: &App) {
    let directories = font_directories();
    let mut loaded = [false; 3];
    let mut fonts: Vec<std::borrow::Cow<'static, [u8]>> = Vec::new();
    for (index, (files, _)) in BUNDLED_FONTS.iter().enumerate() {
        let datas: Vec<Vec<u8>> = files
            .iter()
            .filter_map(|file| directories.iter().find_map(|directory| std::fs::read(directory.join(file)).ok()))
            .collect();
        if datas.len() == files.len() {
            loaded[index] = true;
            fonts.extend(datas.into_iter().map(std::borrow::Cow::Owned));
        }
    }
    if cfg!(target_os = "macos") {
        let system = std::path::Path::new("/System/Library/Fonts");
        let terminal = std::path::Path::new("/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts");
        let files = [
            system.join("NewYork.ttf"),
            system.join("NewYorkItalic.ttf"),
            terminal.join("SF-Mono-Regular.otf"),
            terminal.join("SF-Mono-Bold.otf"),
        ];
        fonts.extend(files.iter().filter_map(|path| std::fs::read(path).ok()).map(std::borrow::Cow::Owned));
    }
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::warn!("the Easel's fonts did not load: {error:#}");
        loaded = [false; 3];
    }
    let _ = BUNDLED.set(loaded);
}

fn bundled(index: usize) -> bool {
    BUNDLED.get().is_some_and(|loaded| loaded[index])
}

fn easel_font(font: CoreEaselFont, weight: CoreEaselFontWeight) -> Font {
    // Inter and EB Garamond take the weight on their axis; Space Mono has a regular and a bold face.
    let (family, bundled) = match font {
        CoreEaselFont::Clean => (theme::ui_font_family(), false),
        CoreEaselFont::Hip if bundled(0) => (BUNDLED_FONTS[0].1, true),
        CoreEaselFont::Fancy if bundled(1) => (BUNDLED_FONTS[1].1, true),
        CoreEaselFont::Mono if bundled(2) => (BUNDLED_FONTS[2].1, true),
        CoreEaselFont::Hip => (theme::ui_font_family(), false),
        CoreEaselFont::Mono => (MONO_FAMILY, false),
        CoreEaselFont::Fancy => (SERIF_FAMILY, false),
    };
    Font {
        weight: match weight {
            CoreEaselFontWeight::Regular => FontWeight::NORMAL,
            CoreEaselFontWeight::Bold => FontWeight::BOLD,
            CoreEaselFontWeight::Heavy if bundled => FontWeight::EXTRA_BOLD,
            // Core Text's heavy face reads as weight 780 and its black one as 810: 800 would pick black.
            CoreEaselFontWeight::Heavy => FontWeight(780.),
            CoreEaselFontWeight::Black => FontWeight::BLACK,
        },
        ..gpui::font(family)
    }
}

/// The link color, as the system draws links.
fn link_color(dark: bool) -> Hsla {
    if dark { gpui::rgb(0x419cff).into() } else { gpui::rgb(0x0068da).into() }
}

/// How a part of a text looks: its own formats over the style's font, and the composing underline.
fn styled_run(
    len: usize,
    font: &Font,
    color: Hsla,
    format: Option<&CoreEaselTextFormat>,
    marked: bool,
    dark: bool,
    thickness: Pixels,
) -> TextRun {
    let mut font = font.clone();
    let mut color = color;
    let (mut underline, mut strikethrough) = (marked, false);
    if let Some(format) = format {
        if format.bold && font.weight < FontWeight::BOLD {
            font.weight = FontWeight::BOLD;
        }
        if format.italic {
            font.style = FontStyle::Italic;
        }
        underline |= format.underline;
        strikethrough = format.strikethrough;
        if format.link.is_some() {
            color = link_color(dark);
            underline = true;
        }
    }
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: underline.then_some(UnderlineStyle { color: Some(color), thickness, wavy: false }),
        strikethrough: strikethrough.then_some(StrikethroughStyle { color: Some(color), thickness }),
    }
}

fn run(len: usize, font: Font, color: Hsla) -> TextRun {
    TextRun { len, font, color, background_color: None, underline: None, strikethrough: None }
}

/// What a text box's lines are laid out with: the text's formats and the composing range, in the string's bytes.
#[derive(Clone, Copy, Default)]
struct Marks<'a> {
    formats: &'a [CoreEaselTextFormat],
    marked: Option<&'a Range<usize>>,
    dark: bool,
}

/// A text box's lines `width` wide, at `scale` view points to an Easel point (its fit to the frame included).
fn layout_text(
    text: &CoreEaselText,
    string: &str,
    width: Pixels,
    scale: f32,
    color: Hsla,
    marks: Marks,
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
    // Where a format or the composing range starts or ends, in bytes, with the format from there on.
    let formats: Vec<(Range<usize>, &CoreEaselTextFormat)> = marks
        .formats
        .iter()
        .map(|format| {
            let start = utf16_to_byte(string, format.location as usize);
            (start..utf16_to_byte(string, (format.location + format.length) as usize), format)
        })
        .filter(|(range, _)| !range.is_empty())
        .collect();
    // Lines under and through the text grow with its size, as the face's own underline does.
    let thickness = (font_size * 0.07).max(px(1.));
    let mut paragraphs = Vec::new();
    let mut top = px(0.);
    let mut start = 0;
    for piece in string.split('\n') {
        let end = start + piece.len();
        let mut cuts: Vec<usize> = vec![start, end];
        for (range, _) in &formats {
            cuts.extend([range.start, range.end]);
        }
        if let Some(marked) = marks.marked {
            cuts.extend([marked.start, marked.end]);
        }
        cuts.retain(|cut| (start..=end).contains(cut));
        cuts.sort_unstable();
        cuts.dedup();
        let mut runs: Vec<TextRun> = cuts
            .windows(2)
            .map(|pair| {
                let format = formats.iter().find(|(range, _)| range.contains(&pair[0])).map(|(_, format)| *format);
                let marked = marks.marked.is_some_and(|marked| marked.contains(&pair[0]));
                styled_run(pair[1] - pair[0], &font, color, format, marked, marks.dark, thickness)
            })
            .collect();
        if runs.is_empty() {
            runs.push(run(0, font.clone(), color));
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
        start = end + 1;
    }
    TextLayout { paragraphs, line_height, shift, width, center: text.style != CoreEaselTextStyle::Body, height: top }
}

/// How tall a text box `width` Easel points wide is for its text at `fit` of its style's size, in Easel points.
fn measure(text: &CoreEaselText, width: f64, fit: f64, window: &Window) -> f64 {
    let (string, formats) =
        if text.string.is_empty() { (placeholder(), &[][..]) } else { (text.string.as_str(), text.formats.as_slice()) };
    let inner = px(((width - 2. * TEXT_INSET).max(1.)) as f32);
    let marks = Marks { formats, ..Marks::default() };
    let layout = layout_text(text, string, inner, fit as f32, gpui::black(), marks, window);
    let metrics = core::font_metrics(text.font, text.style);
    (f32::from(layout.height) as f64).ceil().max((metrics.size * fit * metrics.line_height).ceil()) + 4.
}

/// How much a text shrinks to fit its fixed frame, from 1 (its style's size) down to a quarter.
fn text_fit(text: &CoreEaselText, frame: CoreEaselSize, window: &Window) -> f64 {
    if measure(text, frame.width, 1., window) <= frame.height + 0.5 {
        return 1.;
    }
    let (mut low, mut high) = (0.25, 1.);
    for _ in 0..10 {
        let middle = (low + high) / 2.;
        if measure(text, frame.width, middle, window) <= frame.height + 0.5 {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// The rectangle two corners span.
fn rect_between(from: CoreEaselPoint, to: CoreEaselPoint) -> CoreEaselRect {
    CoreEaselRect {
        x: from.x.min(to.x),
        y: from.y.min(to.y),
        width: (to.x - from.x).abs(),
        height: (to.y - from.y).abs(),
    }
}

fn union(a: CoreEaselRect, b: CoreEaselRect) -> CoreEaselRect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    CoreEaselRect { x, y, width: a.max_x().max(b.max_x()) - x, height: a.max_y().max(b.max_y()) - y }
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

/// The pictures an Easel's objects show, by file name.
fn image_names(document: &CoreEaselDocument) -> impl Iterator<Item = &str> {
    document.objects.iter().filter_map(|object| match &object.content {
        CoreEaselContent::Image { image } => Some(image.file_name.as_str()),
        CoreEaselContent::Capture { capture } => Some(capture.file_name.as_str()),
        CoreEaselContent::Link { link } => link.file_name.as_deref(),
        CoreEaselContent::Shape { .. } | CoreEaselContent::Text { .. } => None,
    })
}

/// Draws an Easel's objects with one Easel point `scale` view points from `origin`, as AppKit's
/// `BrowserEaselRenderer.draw` does for the canvas and the pictures made of it. `skip` is the text being typed,
/// drawn apart; `hinted` is the selected object, whose empty text shows the placeholder.
#[allow(clippy::too_many_arguments)]
fn paint_objects(
    document: &CoreEaselDocument,
    images: &HashMap<String, Option<Arc<RenderImage>>>,
    origin: Point<Pixels>,
    scale: f32,
    dark: bool,
    skip: Option<&str>,
    hinted: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    let ink = ink(document.palette, dark);
    for object in &document.objects {
        if skip == Some(object.id.as_str()) {
            continue;
        }
        let rect = Bounds::new(
            point(px(object.frame.x as f32 * scale), px(object.frame.y as f32 * scale)),
            size(px(object.frame.width as f32 * scale), px(object.frame.height as f32 * scale)),
        ) + origin;
        match &object.content {
            CoreEaselContent::Shape { shape } => paint_shape(shape, rect, scale, document.palette, dark, window),
            CoreEaselContent::Text { text } => {
                let hint = text.string.is_empty() && hinted == Some(object.id.as_str());
                if text.string.is_empty() && !hint {
                    continue;
                }
                let string = if hint { placeholder() } else { text.string.as_str() };
                let color = if hint { Hsla { a: 0.35, ..ink } } else { ink };
                let inset = px(TEXT_INSET as f32 * scale);
                // A frame keeps its size; text that would overflow it shrinks.
                let size = CoreEaselSize { width: object.frame.width, height: object.frame.height };
                let fit = text_fit(text, size, window) as f32;
                let formats = if hint { &[][..] } else { text.formats.as_slice() };
                let layout = layout_text(
                    text,
                    string,
                    (rect.size.width - inset * 2.).max(px(1.)),
                    scale * fit,
                    color,
                    Marks { formats, marked: None, dark },
                    window,
                );
                layout.paint(rect.origin + point(inset, px(0.)), window, cx);
            }
            CoreEaselContent::Image { image } => {
                let picture = images.get(&image.file_name).cloned().flatten();
                paint_picture(picture, rect, px(0.), dark, window);
            }
            CoreEaselContent::Capture { capture } => {
                let picture = images.get(&capture.file_name).cloned().flatten();
                let radius = px(CARD_RADIUS * scale);
                paint_picture(picture, rect, radius, dark, window);
                let edge = if dark { gpui::hsla(0., 0., 0.41, 1.) } else { gpui::hsla(0., 0., 0., 0.1) };
                window.paint_quad(gpui::outline(rect, edge, gpui::BorderStyle::Solid).corner_radii(radius));
            }
            CoreEaselContent::Link { link } => {
                let picture = link.file_name.as_ref().and_then(|name| images.get(name).cloned().flatten());
                if link.is_live {
                    // The live page covers all but the bar; the card under it shows while the page loads.
                    let bar = px(core::LINK_LIVE_BAR_HEIGHT as f32 * scale);
                    let below = Bounds::new(
                        rect.origin + point(px(0.), bar),
                        size(rect.size.width, (rect.size.height - bar).max(px(1.))),
                    );
                    paint_link_card(link, picture, below, scale, dark, window, cx);
                    paint_live_link_bar(
                        link,
                        Bounds::new(rect.origin, size(rect.size.width, bar)),
                        scale,
                        dark,
                        window,
                        cx,
                    );
                } else {
                    paint_link_card(link, picture, rect, scale, dark, window, cx);
                }
            }
        }
    }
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
    paint_picture_in(image, rect, Corners::all(radius), dark, window);
}

fn paint_picture_in(
    image: Option<Arc<RenderImage>>,
    rect: Bounds<Pixels>,
    radius: Corners<Pixels>,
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
    window.paint_image(rect, image_bounds, radius, image, 0, false).ok();
}

/// A pasted address: the page's picture across the top, then its site, title and summary, on a rounded card.
fn paint_link_card(
    link: &CoreEaselLink,
    picture: Option<Arc<RenderImage>>,
    rect: Bounds<Pixels>,
    scale: f32,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let radius = px(CARD_RADIUS * scale);
    let card_fill: Hsla = if dark { gpui::hsla(0., 0., 0.16, 1.) } else { gpui::white() };
    window.paint_quad(fill(rect, card_fill).corner_radii(radius));
    let inset = px(12. * scale);
    let mut top = rect.top();
    if let Some(picture) = picture {
        let height = (rect.size.width * 9. / 16.).min((rect.size.height - px(88. * scale)).max(px(0.)));
        let area = Bounds::new(rect.origin, size(rect.size.width, height));
        let corners = Corners { top_left: radius, top_right: radius, bottom_left: px(0.), bottom_right: px(0.) };
        paint_picture_in(Some(picture), area, corners, dark, window);
        top += height;
    }
    top += inset - px(2. * scale);
    let width = (rect.size.width - inset * 2.).max(px(1.));
    let secondary = if dark { gpui::hsla(0., 0., 1., 0.55) } else { gpui::hsla(0., 0., 0., 0.5) };
    let ink = if dark { gpui::white() } else { gpui::black() };
    let host = core::link_host(link.url_string.clone());
    let summary = link.summary.clone().unwrap_or_default();
    let lines = [
        (host.as_str(), 11., FontWeight::MEDIUM, secondary, 1),
        (link.title.as_str(), 14., FontWeight::SEMIBOLD, ink, 2),
        (summary.as_str(), 12., FontWeight::NORMAL, secondary, 3),
    ];
    for (string, font_size, weight, color, count) in lines {
        let bottom = rect.bottom() - inset / 2.;
        if string.is_empty() || top >= bottom {
            continue;
        }
        let font = Font { weight, ..gpui::font(theme::ui_font_family()) };
        let height = paint_wrapped(
            string,
            &font,
            px(font_size * scale),
            color,
            Bounds::new(point(rect.left() + inset, top), size(width, bottom - top)),
            count,
            window,
            cx,
        );
        top += height + px(3. * scale);
    }
    let edge = if dark { gpui::hsla(0., 0., 0.41, 1.) } else { gpui::hsla(0., 0., 0., 0.1) };
    window.paint_quad(gpui::outline(rect, edge, gpui::BorderStyle::Solid).corner_radii(radius));
}

/// The bar over a live card's page, which moves it: its site and title, on the card's rounded top.
fn paint_live_link_bar(
    link: &CoreEaselLink,
    rect: Bounds<Pixels>,
    scale: f32,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let radius = px(CARD_RADIUS * scale);
    let bar_fill = if dark { gpui::hsla(0., 0., 0.22, 1.) } else { gpui::hsla(0., 0., 0.93, 1.) };
    window.paint_quad(fill(rect, bar_fill).corner_radii(Corners {
        top_left: radius,
        top_right: radius,
        bottom_left: px(0.),
        bottom_right: px(0.),
    }));
    let color = if dark { gpui::hsla(0., 0., 1., 0.7) } else { gpui::hsla(0., 0., 0., 0.6) };
    let font = Font { weight: FontWeight::MEDIUM, ..gpui::font(theme::ui_font_family()) };
    let label = format!("{} — {}", core::link_host(link.url_string.clone()), link.title);
    let width = (rect.size.width - px(20. * scale)).max(px(1.));
    let line = truncated(&label, px(11. * scale), &font, color, width, window);
    let height = line.ascent + line.descent;
    let at = point(rect.left() + px(10. * scale), rect.center().y - height / 2.);
    line.paint(at, height, TextAlign::Left, None, window, cx).ok();
}

/// Text wrapped by words at most `lines` lines and `bounds` tall, from the top of `bounds`, its last visible line cut
/// with an ellipsis. Returns the height it took.
#[allow(clippy::too_many_arguments)]
fn paint_wrapped(
    string: &str,
    font: &Font,
    font_size: Pixels,
    color: Hsla,
    bounds: Bounds<Pixels>,
    lines: usize,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let text_system = window.text_system().clone();
    let shape = |text: &str| {
        text_system
            .shape_text(
                SharedString::from(text.to_owned()),
                font_size,
                &[run(text.len(), font.clone(), color)],
                Some(bounds.size.width),
                None,
            )
            .ok()
            .and_then(|mut lines| lines.pop())
            .unwrap_or_default()
    };
    let probe = text_system.shape_line("X".into(), font_size, &[run(1, font.clone(), color)], None);
    let line_height = probe.ascent + probe.descent;
    let room = ((f32::from(bounds.size.height) / f32::from(line_height)).floor() as usize).max(1);
    let lines = lines.min(room);
    let whole = shape(string);
    let rows = rows_of(&whole);
    if rows.len() <= lines {
        whole.paint(bounds.origin, line_height, TextAlign::Left, Some(bounds), window, cx).ok();
        return (line_height * rows.len() as f32).min(bounds.size.height);
    }
    let last = rows[lines - 1].start;
    if lines > 1 {
        shape(&string[..last]).paint(bounds.origin, line_height, TextAlign::Left, Some(bounds), window, cx).ok();
    }
    let rest = truncated(string[last..].trim_start(), font_size, font, color, bounds.size.width, window);
    rest.paint(
        bounds.origin + point(px(0.), line_height * (lines - 1) as f32),
        line_height,
        TextAlign::Left,
        None,
        window,
        cx,
    )
    .ok();
    (line_height * lines as f32).min(bounds.size.height)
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
    /// Which corners of what shows of the canvas (top left, top right, bottom right, bottom left) an object reaches,
    /// as the last frame painted them: the page frame cuts those to its rounded corners.
    pub corner_hits: Rc<std::cell::Cell<[bool; 4]>>,
    /// Its fill takes the page frame's rounded corners, which the window says (not in full screen).
    pub rounded: bool,
    /// The share panel's bounds in the window, as last laid out.
    share_bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The tools' tooltips as this frame laid them out, and as the system last took them.
    tool_tips: Rc<std::cell::RefCell<(Vec<([f64; 4], String)>, Vec<([f64; 4], String)>)>>,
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
    /// How far a pinch zoomed in on the canvas, from 1 (its width filling the view) to 4.
    zoom: f32,
    /// The engine live link cards show their pages with, once the window gives it.
    pages: Option<LinkPages>,
    /// The page of each live link card, by object.
    live_pages: HashMap<String, LivePage>,
    /// Pages asked to close, kept until the engine says they did.
    closing_pages: Vec<(PageId, PageSurface)>,
    /// Link cards waiting for their page's answer.
    fetching: std::collections::HashSet<String>,
}

/// What live link cards need of the window: its engine, the profile the Easel's Space keeps, and the shortcuts a
/// page must leave to the window.
pub struct LinkPages {
    pub engine: Rc<dyn PageEngine>,
    pub profile_path: Option<String>,
    pub reserve: fn(&gpui::NativeView),
}

/// A live link card's page.
struct LivePage {
    url: String,
    page: PageId,
    surface: PageSurface,
    /// The pinch's zoom its view shows at, which magnifies the page as laid out at 1x.
    scale: f32,
}

/// The browser a page's answer is asked as, for a card's title, summary and picture.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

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
            corner_hits: Default::default(),
            rounded: true,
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
            share_bounds: Rc::default(),
            tool_tips: Rc::default(),
            images_revision,
            typing_layout: None,
            zoom: 1.,
            pages: None,
            live_pages: HashMap::new(),
            closing_pages: Vec::new(),
            fetching: std::collections::HashSet::new(),
        }
    }

    /// Lets live link cards show their pages with the window's engine.
    pub fn set_pages(&mut self, pages: LinkPages, cx: &mut Context<Self>) {
        self.pages = Some(pages);
        cx.notify();
    }

    /// The engine made a page: a surface that waits for it (Linux) fits it in.
    pub fn page_created(&self, page: PageId) {
        if let Some(live) = self.live_pages.values().find(|live| live.page == page) {
            live.surface.page_created();
        }
    }

    /// A page the Easel closed is gone: its surface can go.
    pub fn page_closed(&mut self, page: PageId) {
        self.closing_pages.retain(|(closing, _)| *closing != page);
    }

    /// Closes every live page as the editor goes: the window keeps their surfaces until they are gone.
    pub fn release_pages(&mut self) -> Vec<(PageId, PageSurface)> {
        let ids: Vec<String> = self.live_pages.keys().cloned().collect();
        for id in ids {
            self.close_live_page(&id);
        }
        std::mem::take(&mut self.closing_pages)
    }

    fn close_live_page(&mut self, id: &str) {
        let Some(live) = self.live_pages.remove(id) else { return };
        if let Some(pages) = &self.pages {
            live.surface.yield_focus();
            live.surface.hide();
            pages.engine.close(live.page);
        }
        self.closing_pages.push((live.page, live.surface));
    }

    /// Each live link card has its page, at the address it shows; cards that are no longer live let theirs go.
    fn sync_live_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted: Vec<(String, String, CoreEaselRect)> = self
            .document()
            .map(|document| {
                document
                    .objects
                    .iter()
                    .filter_map(|object| {
                        let link = editor::link_of(object).filter(|link| link.is_live)?;
                        let url = link.video_url_string.clone().unwrap_or_else(|| link.url_string.clone());
                        Some((object.id.clone(), url, object.frame))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let gone: Vec<String> = self
            .live_pages
            .iter()
            .filter(|(id, live)| !wanted.iter().any(|(wanted, url, _)| wanted == *id && *url == live.url))
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.close_live_page(&id);
        }
        let Some(pages) = &self.pages else { return };
        let (engine, profile_path, reserve) = (pages.engine.clone(), pages.profile_path.clone(), pages.reserve);
        for (id, url, frame) in wanted {
            if self.live_pages.contains_key(&id) {
                continue;
            }
            let surface = match PageSurface::new(window, cx, reserve) {
                Ok(surface) => surface,
                Err(error) => {
                    log::error!("no page surface for a live link card: {error:#}");
                    return;
                }
            };
            surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
            // Magnified, the page is cut to the canvas where it shows, as a scroll view cuts its magnified document.
            surface.set_clips_where_shown(true, cx);
            let rect = self.view_rect(frame);
            let size = (f32::from(rect.size.width) as i32, f32::from(rect.size.height) as i32);
            // SAFETY: the surface's handle is live while the surface is, which the Easel keeps until the page closed.
            let page =
                unsafe { engine.create_page_in_profile(surface.parent(), size, &url, false, profile_path.as_deref()) };
            let Some(page) = page else { continue };
            surface.set_page(page, engine.clone());
            self.live_pages.insert(id, LivePage { url, page, surface, scale: 1. });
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

    /// View points per Easel point with the canvas filling the view's width, before a pinch zooms it.
    fn base_scale(&self) -> f32 {
        f32::from(self.size.width).max(1.) / core::easel_width() as f32
    }

    /// View points per Easel point.
    fn scale(&self) -> f32 {
        self.base_scale() * self.zoom
    }

    /// A pinch zooms in on the canvas, from its width filling the view to four times that, around the pinch.
    fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        let zoom = (self.zoom * (1. + event.delta)).clamp(1., 4.);
        if zoom == self.zoom {
            return;
        }
        let at = self.document_point(event.position);
        self.zoom = zoom;
        // The point under the pinch stays under it.
        let scale = self.scale();
        let origin = event.position - point(px(at.x as f32 * scale), px(at.y as f32 * scale));
        let offset = self.scroll.offset() + (origin - self.origin);
        let content = size(self.size.width * zoom, self.canvas_height());
        self.scroll.set_offset(point(
            offset.x.clamp((self.size.width - content.width).min(px(0.)), px(0.)),
            offset.y.clamp((self.size.height - content.height).min(px(0.)), px(0.)),
        ));
        self.origin = origin;
        cx.notify();
    }

    /// The canvas's height in view points: 400 Easel points past its last object, and at least the view's.
    fn canvas_height(&self) -> Pixels {
        let bottom = self.document().map_or(0., easels::content_bottom) + BOTTOM_ROOM;
        px(bottom as f32 * self.scale()).max(self.size.height)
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
        move |text, width| measure(text, width, 1., window)
    }

    fn image(&mut self, name: &str) -> Option<Arc<RenderImage>> {
        let revision = self.store.borrow().revision;
        if revision != self.images_revision {
            // A picture missing before may be there now, and a live capture may have written a new one under the
            // same name.
            let store = self.store.borrow();
            let since = self.images_revision;
            self.images.retain(|name, image| image.is_some() && !store.written_since(name, &self.easel_id, since));
            drop(store);
            self.images_revision = revision;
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
                editor.set_selected(None);
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn hit(&self, point: CoreEaselPoint) -> Option<String> {
        let document = &self.editor.as_ref()?.document;
        core::hit(point, &document.objects, (8. / self.base_scale()) as f64).map(str::to_owned)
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
        let pad = (4. / self.base_scale()) as f64;
        let edge = frame.inset(-pad, -pad);
        vec![
            (CoreEaselHandle::TopLeft, CoreEaselPoint { x: edge.x, y: edge.y }),
            (CoreEaselHandle::TopRight, CoreEaselPoint { x: edge.max_x(), y: edge.y }),
            (CoreEaselHandle::BottomLeft, CoreEaselPoint { x: edge.x, y: edge.max_y() }),
            (CoreEaselHandle::BottomRight, CoreEaselPoint { x: edge.max_x(), y: edge.max_y() }),
        ]
    }

    fn handle_at(&self, point: CoreEaselPoint, object: &CoreEaselObject) -> Option<CoreEaselHandle> {
        let reach = (7. / self.base_scale()) as f64;
        self.handle_points(object)
            .into_iter()
            .find(|(_, at)| (at.x - point.x).hypot(at.y - point.y) <= reach)
            .map(|(handle, _)| handle)
    }

    /// The open arrow's place on a capture, in Easel points; `None` on a capture too small for it.
    fn capture_open_rect(&self, frame: CoreEaselRect) -> Option<CoreEaselRect> {
        // In the canvas's points before a pinch's zoom, which scales the bar with it.
        let scale = self.base_scale();
        let (x, y, width, height) =
            (frame.x as f32 * scale, frame.y as f32 * scale, frame.width as f32 * scale, frame.height as f32 * scale);
        if width <= 80. || height <= 50. {
            return None;
        }
        let (x, y) = (x + width - 35., y + height - 42. + 6.5);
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
                if let Some(drag) = &self.drag
                    && matches!(drag, Drag::Marquee { .. })
                {
                    return CursorStyle::Arrow;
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
                // Shift or Command adds to the selection or takes out of it.
                let extends = event.modifiers.shift || event.modifiers.platform;
                let editor = self.editor.as_mut().expect("checked");
                if !extends
                    && event.click_count == 2
                    && let Some(id) = hit.clone()
                    && editor::object(&editor.document, &id).and_then(editor::text_of).is_some()
                {
                    self.begin_typing(&id, false, window, cx);
                    return;
                }
                if !extends
                    && let Some(selected) = editor.selected_object().cloned()
                    && let Some(handle) = self.handle_at(point, &selected)
                {
                    self.drag = Some(Drag::Resize { id: selected.id.clone(), handle, start: selected });
                    cx.notify();
                    return;
                }
                let editor = self.editor.as_mut().expect("checked");
                match hit.and_then(|id| editor::object(&editor.document, &id).cloned()) {
                    Some(object) if extends => {
                        editor.toggle_selection(&object.id);
                        if editor.is_selected(&object.id) {
                            self.begin_group_move(point);
                        }
                    }
                    Some(object) if editor.selection().len() > 1 && editor.is_selected(&object.id) => {
                        self.begin_group_move(point);
                    }
                    Some(object) => {
                        editor.set_selected(Some(object.id.clone()));
                        // ⌘-click follows a link in a text.
                        if event.modifiers.platform
                            && let Some(url) = self.text_link_at(point, &object, window)
                        {
                            cx.emit(EaselEvent::OpenLink(url));
                            cx.notify();
                            return;
                        }
                        if event.click_count == 2
                            && let Some(link) = editor::link_of(&object)
                        {
                            cx.emit(EaselEvent::OpenLink(link.url_string.clone()));
                            cx.notify();
                            return;
                        }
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
                    None => {
                        let base = if extends { editor.selection().to_vec() } else { Vec::new() };
                        editor.select(base.clone());
                        self.drag = Some(Drag::Marquee { from: point, to: point, base });
                    }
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
        let scale = self.base_scale() as f64;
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
            Some(Drag::MoveGroup { starts, from }) => {
                let (mut dx, mut dy) = (point.x - from.x, point.y - from.y);
                self.guides = (Vec::new(), Vec::new());
                if editor.document.uses_alignment_guides
                    && !event.modifiers.platform
                    && let Some(union) = starts.iter().map(|(_, frame)| *frame).reduce(union)
                {
                    let others: Vec<CoreEaselRect> = editor
                        .document
                        .objects
                        .iter()
                        .filter(|object| !starts.iter().any(|(id, _)| *id == object.id))
                        .map(|object| object.frame)
                        .collect();
                    let snap = core::snap_offset(union.offset(dx, dy), others, 6. / scale);
                    dx += snap.offset.x;
                    dy += snap.offset.y;
                    self.guides = (snap.verticals, snap.horizontals);
                }
                for (id, start) in starts {
                    self.set_live(&id, |object| object.frame = start.offset(dx, dy));
                }
            }
            Some(Drag::Marquee { from, base, .. }) => {
                let mut ids = base.clone();
                ids.extend(
                    self.editor
                        .as_ref()
                        .map(|editor| editor.objects_intersecting(rect_between(from, point)))
                        .unwrap_or_default(),
                );
                if let Some(editor) = &mut self.editor {
                    editor.select(ids);
                }
                self.drag = Some(Drag::Marquee { from, to: point, base });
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
                    // A text box keeps the frame it is dragged to; its text shrinks to fit it.
                    let frame = core::resized_frame(start.frame, handle, point, keeps_aspect);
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
            Drag::MoveGroup { starts, .. } => {
                match starts.first().and_then(|(id, start)| {
                    live.as_ref().and_then(|document| editor::object(document, id)).map(|object| (object.frame, *start))
                }) {
                    Some((frame, start)) if frame != start => {
                        editor.move_selection(frame.x - start.x, frame.y - start.y);
                        true
                    }
                    _ => false,
                }
            }
            Drag::Marquee { .. } => false,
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
        if editor.selection().is_empty() {
            return;
        }
        editor.move_selection(dx, dy);
        self.saved(cx);
    }

    fn begin_group_move(&mut self, from: CoreEaselPoint) {
        let Some(editor) = &self.editor else { return };
        let starts = editor.selected_objects().into_iter().map(|object| (object.id, object.frame)).collect();
        self.drag = Some(Drag::MoveGroup { starts, from });
    }

    /// Select All: every object, with the pointer tool.
    fn select_all_objects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_typing(true, window, cx);
        let Some(editor) = &mut self.editor else { return };
        editor.tool = Tool::Pointer;
        editor.select_all();
        cx.notify();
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
            editor.set_selected(None);
        }
        cx.notify();
    }

    fn undo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(typing) = &mut self.typing {
            let current = typing.state();
            let (from, to) =
                if redo { (&mut typing.redo, &mut typing.undo) } else { (&mut typing.undo, &mut typing.redo) };
            if let Some(state) = from.pop() {
                to.push(current);
                typing.text = state.text;
                typing.formats = state.formats;
                typing.selection = state.selection;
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
        if !editor.selection().is_empty() {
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
        editor.set_selected(Some(id.to_owned()));
        let end = text.string.len();
        self.typing = Some(Typing {
            id: id.to_owned(),
            text: text.string,
            formats: text.formats,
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
            editor.commit_text(&typing.id, &typing.text, typing.formats);
            if editor.document != before {
                self.saved(cx);
            }
        }
        if self.text_focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Keeps the text being typed, as the editor goes or the app quits.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        let Some(typing) = self.typing.take() else { return };
        self.live = None;
        self.typing_layout = None;
        if let Some(editor) = &mut self.editor {
            let before = editor.document.clone();
            editor.commit_text(&typing.id, &typing.text, typing.formats);
            if editor.document != before {
                self.saved(cx);
            }
        }
    }

    /// The text changed while typing: its frame stays, and what would overflow it shrinks as it is typed.
    fn typing_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let Some(typing) = &self.typing else { return };
        let (id, string, formats) = (typing.id.clone(), typing.text.clone(), typing.formats.clone());
        self.offers_title = false;
        let Some(object) = self.document().and_then(|document| editor::object(document, &id)).cloned() else { return };
        let Some(mut text) = editor::text_of(&object).cloned() else { return };
        text.string = string;
        text.formats = formats;
        self.set_live(&id, |object| object.content = CoreEaselContent::Text { text });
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
        let mut range = range.or(typing.marked.clone()).unwrap_or(typing.selection.clone());
        let mut new_text = new_text.to_owned();
        let mut caret = None;
        // Lists start and continue as they are typed.
        if typing.marked.is_none() {
            let (location, length) = typing.utf16(&range);
            if let Some(edit) = core::list_edit(typing.text.clone(), location, length, new_text.clone()) {
                range = utf16_to_byte(&typing.text, edit.location as usize)
                    ..utf16_to_byte(&typing.text, (edit.location + edit.length) as usize);
                caret = Some(edit.caret as usize);
                new_text = edit.text;
            }
        }
        let coalesce = new_text.chars().count() == 1 && range.is_empty() && !new_text.contains(char::is_whitespace);
        if !coalesce || typing.undo.is_empty() {
            typing.undo.push(typing.state());
            typing.redo.clear();
        }
        let (location, removed) = typing.utf16(&range);
        let length = typing.utf16_len();
        typing.formats = core::formats_after_edit(
            std::mem::take(&mut typing.formats),
            length,
            location,
            removed,
            new_text.encode_utf16().count() as u32,
        );
        typing.text.replace_range(range.clone(), &new_text);
        let caret = caret.map_or(range.start + new_text.len(), |caret| utf16_to_byte(&typing.text, caret));
        typing.select(caret, caret);
        typing.marked = None;
        typing.goal_x = None;
        self.typing_changed(window, cx);
    }

    /// ⌘B, ⌘I, ⌘U, ⇧⌘X turn a format on for the selection, or off when all of it has it.
    fn toggle_format(&mut self, kind: CoreEaselTextFormatKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = &mut self.typing else { return };
        if typing.selection.is_empty() {
            return;
        }
        let (location, length) = typing.utf16(&typing.selection);
        typing.undo.push(typing.state());
        typing.redo.clear();
        let total = typing.utf16_len();
        typing.formats = core::toggle_format(std::mem::take(&mut typing.formats), total, location, length, kind);
        self.typing_changed(window, cx);
    }

    /// ⌘K: links the selection to an address, or removes its link.
    fn link_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = &self.typing else { return };
        if typing.selection.is_empty() {
            return;
        }
        let (location, length) = typing.utf16(&typing.selection);
        let current = core::text_link_at(typing.formats.clone(), location).unwrap_or_default();
        let id = typing.id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Some(answer) = crate::ui::dialogs::link_prompt(
                cx,
                ts("browser.easel.link_title"),
                &current,
                "https://",
                ts("browser.easel.link_done"),
                ts("browser.easel.link_remove"),
                openarc_native::RemoveButton::Second,
            )
            .await
            else {
                return;
            };
            let link = match answer {
                openarc_native::LinkAnswer::Link(typed) => core::typed_link(typed),
                openarc_native::LinkAnswer::Remove => None,
            };
            this.update_in(cx, |this, window, cx| {
                let Some(typing) = &mut this.typing else { return };
                if typing.id != id {
                    return;
                }
                typing.undo.push(typing.state());
                typing.redo.clear();
                let total = typing.utf16_len();
                typing.formats =
                    core::set_text_link(std::mem::take(&mut typing.formats), total, location, length, link);
                this.typing_changed(window, cx);
                window.focus(&this.text_focus, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The link of a text under an Easel point, laid out as the canvas draws it.
    fn text_link_at(&self, at: CoreEaselPoint, object: &CoreEaselObject, window: &Window) -> Option<String> {
        let text = editor::text_of(object).filter(|text| text.formats.iter().any(|format| format.link.is_some()))?;
        let size = CoreEaselSize { width: object.frame.width, height: object.frame.height };
        let fit = text_fit(text, size, window) as f32;
        let width = px(((object.frame.width - 2. * TEXT_INSET).max(1.)) as f32);
        let marks = Marks { formats: &text.formats, ..Marks::default() };
        let layout = layout_text(text, &text.string, width, fit, gpui::black(), marks, window);
        let local = point(px((at.x - object.frame.x - TEXT_INSET) as f32), px((at.y - object.frame.y) as f32));
        if local.y < px(0.) || local.y > layout.height {
            return None;
        }
        let index = layout.index_at(local);
        // The character the point is over: before or after the nearest boundary.
        let before = text.string[..index].chars().next_back().map(|ch| index - ch.len_utf8());
        [Some(index), before].into_iter().flatten().filter(|at| *at < text.string.len()).find_map(|at| {
            let position = layout.position(at);
            let next = layout.position(at + text.string[at..].chars().next().map_or(0, char::len_utf8));
            let inside = local.x >= position.x.min(next.x) - px(2.) && local.x <= position.x.max(next.x) + px(2.);
            inside.then(|| core::text_link_at(text.formats.clone(), byte_to_utf16(&text.string, at) as u32)).flatten()
        })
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
        let Some(id) = self.editor.as_ref().and_then(|editor| editor.selected().map(str::to_owned)) else { return };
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
        let Some(id) = self.editor.as_ref().and_then(|editor| editor.selected().map(str::to_owned)) else { return };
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
        let objects = editor.selected_objects();
        let Some(object) = objects.first().cloned() else { return };
        // The objects travel as an Easel in the stored format, with where their pictures are.
        let carrier = CoreEaselDocument { objects, ..editor.document.clone() };
        let Some(json) = core::easel_document_write(carrier).and_then(|bytes| String::from_utf8(bytes.0).ok()) else {
            return;
        };
        let metadata = serde_json::json!({ "easelObject": json, "easel": self.easel_id });
        // The first object's text or address goes along for other apps.
        let text = match &object.content {
            CoreEaselContent::Text { text } => text.string.clone(),
            CoreEaselContent::Link { link } => link.url_string.clone(),
            _ => String::new(),
        };
        let mut entries = vec![ClipboardEntry::String(gpui::ClipboardString::new(text).with_json_metadata(metadata))];
        if editor::link_of(&object).is_none()
            && let Some(name) = editor::file_name(&object)
            && let Some(data) = self.store.borrow_mut().image_data(name, &self.easel_id)
        {
            entries.push(ClipboardEntry::Image(gpui::Image::from_bytes(gpui::ImageFormat::PNG, data.to_vec())));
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
                            editor::set_file_name(&mut object, copied);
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
        // A web address becomes a card that fills in from its page.
        if let Some(url) = item.text().and_then(core::link_address) {
            self.insert_link(&url, center, cx);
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

    /// The web addresses of a drop, else the one its text is, each a link card, 20 points apart from `center` on.
    fn insert_dropped_links(&mut self, links: &gpui::ExternalLinks, center: CoreEaselPoint, cx: &mut Context<Self>) {
        let mut urls: Vec<String> = links.urls.iter().filter_map(|url| core::link_address(url.clone())).collect();
        if urls.is_empty()
            && let Some(url) = links.text.clone().and_then(core::link_address)
        {
            urls.push(url);
        }
        for (index, url) in urls.iter().enumerate() {
            let offset = index as f64 * 20.;
            self.insert_link(url, CoreEaselPoint { x: center.x + offset, y: center.y + offset }, cx);
        }
    }

    /// A card for a web address, filled in from its page: the picture across the top, then the site, the title and
    /// the summary (`og:` tags, read by the core). The page's answer joins the step that inserted the card.
    fn insert_link(&mut self, url: &str, center: CoreEaselPoint, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        let id = editor.insert_link(url, center);
        self.saved(cx);
        self.fetching.insert(id.clone());
        let (url, easel_id) = (url.to_owned(), self.easel_id.clone());
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let page = executor.spawn(async move { fetch_link(&url) }).await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&id);
                let Some((mut link, picture)) = page else { return };
                if this.easel_id != easel_id {
                    return;
                }
                if let Some(png) = picture {
                    link.file_name = Some(this.store.borrow_mut().add_image(png, &easel_id, "png"));
                }
                if let Some(editor) = &mut this.editor
                    && editor.fill_link(link, &id)
                {
                    this.saved(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn choose_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let center = self.visible_center();
        // Pictures, several at once, in a sheet on the window on macOS.
        let panel = crate::ui::dialogs::FilePanel { types: &["public.image"], title: "", message: "" };
        let paths = crate::ui::dialogs::open_paths(window, cx, true, &panel);
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = paths.await else { return };
            let pictures: Vec<Vec<u8>> = paths.iter().filter_map(|path| std::fs::read(path).ok()).collect();
            this.update(cx, |this, cx| this.insert_pictures(pictures, center, cx)).ok();
        })
        .detach();
    }

    fn visible_center(&self) -> CoreEaselPoint {
        let scale = self.scale();
        let offset = -self.scroll.offset();
        CoreEaselPoint {
            x: ((f32::from(offset.x) + f32::from(self.size.width) / 2.) / scale) as f64,
            y: ((f32::from(offset.y) + f32::from(self.size.height) / 2.) / scale) as f64,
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
        editor.set_selected(hit.clone());
        cx.notify();
        let can_paste = cx.read_from_clipboard().is_some_and(|item| !item.entries().is_empty());
        let mut items: Vec<(MenuItem, MenuChoice)> = Vec::new();
        match hit.as_deref().and_then(|id| editor::object(&editor.document, id)).cloned() {
            Some(object) => {
                // The links in a text, each once.
                let mut text_links: Vec<String> = Vec::new();
                for link in editor::text_of(&object)
                    .into_iter()
                    .flat_map(|text| &text.formats)
                    .filter_map(|format| format.link.clone())
                {
                    if !text_links.contains(&link) {
                        text_links.push(link);
                    }
                }
                for link in &text_links {
                    let name = core::link_host(link.clone());
                    items.push((
                        MenuItem::new(crate::ui::settings::tf("browser.easel.open_link", &[&name]), true),
                        MenuChoice::OpenLink(link.clone()),
                    ));
                }
                if !text_links.is_empty() {
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                if let Some(link) = editor::link_of(&object) {
                    let title = if link.is_live {
                        ts("browser.easel.show_as_card")
                    } else if link.video_url_string.is_some() {
                        ts("browser.easel.play_video")
                    } else {
                        ts("browser.easel.show_live_page")
                    };
                    items.push((MenuItem::new(title, true), MenuChoice::LinkLive(!link.is_live)));
                    items.push((
                        MenuItem::new(ts("browser.easel.open_page"), true),
                        MenuChoice::OpenLink(link.url_string.clone()),
                    ));
                    items.push((
                        MenuItem::new(ts("browser.easel.copy_page_link"), true),
                        MenuChoice::CopyLink(link.url_string.clone()),
                    ));
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                if let Some(capture) = editor::capture_of(&object) {
                    items.push((
                        MenuItem::new(ts("browser.easel.open_page"), true),
                        MenuChoice::OpenPage(capture.url_string.clone()),
                    ));
                    items.push((
                        MenuItem::new(ts("browser.easel.copy_page_link"), true),
                        MenuChoice::CopyLink(capture.url_string.clone()),
                    ));
                    let mut live = MenuItem::new(ts("browser.easel.live_capture"), true);
                    live.checked = capture.is_live;
                    items.push((live, MenuChoice::Live(!capture.is_live)));
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                if let CoreEaselContent::Image { image } = &object.content {
                    let key = if image.alt_text.is_some() {
                        "browser.easel.edit_description"
                    } else {
                        "browser.easel.add_description"
                    };
                    items.push((MenuItem::new(t(key), true), MenuChoice::Description));
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                if editor::text_of(&object).is_some_and(|text| !text.is_title) {
                    items.push((MenuItem::new(ts("browser.easel.make_title"), true), MenuChoice::MakeTitle));
                    items.push((MenuItem::separator(), MenuChoice::None));
                }
                items.push((MenuItem::new(ts("browser.easel.bring_to_front"), true), MenuChoice::BringToFront));
                items.push((MenuItem::new(ts("browser.easel.send_to_back"), true), MenuChoice::SendToBack));
                items.push((MenuItem::new(ts("browser.easel.delete_object"), true), MenuChoice::Delete));
                items.push((MenuItem::separator(), MenuChoice::None));
                items.push((MenuItem::new(ts("browser.menu.cut"), true), MenuChoice::Cut));
                items.push((MenuItem::new(ts("browser.menu.copy"), true), MenuChoice::Copy));
                items.push((MenuItem::new(ts("browser.menu.paste"), can_paste), MenuChoice::Paste(None)));
                items.push((MenuItem::separator(), MenuChoice::None));
                items.push((MenuItem::new(ts("browser.easel.duplicate"), true), MenuChoice::Duplicate));
            }
            None => {
                items.push((MenuItem::new(ts("browser.menu.paste"), can_paste), MenuChoice::Paste(Some(point))));
                items.push((MenuItem::separator(), MenuChoice::None));
                items.push((MenuItem::new(ts("browser.easel.color_palette"), true), MenuChoice::None));
                for (palette, title) in [
                    (CoreEaselPalette::Vibrant, ts("browser.easel.palette.vibrant")),
                    (CoreEaselPalette::Chill, ts("browser.easel.palette.chill")),
                ] {
                    let mut item = MenuItem::new(title, true).nested(1);
                    item.checked = editor.document.palette == palette;
                    items.push((item, MenuChoice::Palette(palette)));
                }
                let mut guides = MenuItem::new(ts("browser.easel.use_alignment_guides"), true);
                guides.checked = editor.document.uses_alignment_guides;
                items.push((guides, MenuChoice::Guides(!editor.document.uses_alignment_guides)));
            }
        }
        let target = hit;
        let position = event.position;
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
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
            MenuChoice::OpenLink(url) => {
                cx.emit(EaselEvent::OpenLink(url));
                return;
            }
            MenuChoice::LinkLive(live) => editor.set_link_live(live, id),
            MenuChoice::CopyLink(url) => {
                cx.write_to_clipboard(ClipboardItem::new_string(url));
                return;
            }
            MenuChoice::Live(live) => editor.set_live(live, id),
            MenuChoice::MakeTitle => editor.make_title(id),
            MenuChoice::Description => return self.ask_for_description(id.to_owned(), window, cx),
            MenuChoice::BringToFront => editor.bring_to_front(id),
            MenuChoice::SendToBack => editor.send_to_back(id),
            MenuChoice::Delete => {
                editor.set_selected(Some(id.to_owned()));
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

    /// The control file's `easel-describe`: a picture's description as the sheet saves it; what it keeps now.
    pub(crate) fn describe(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> String {
        let Some(editor) = &mut self.editor else { return "error: no Easel".to_owned() };
        editor.set_alt_text(text, id);
        let kept = editor::object(&editor.document, id).and_then(|object| match &object.content {
            CoreEaselContent::Image { image } => Some(image.alt_text.clone().unwrap_or_default()),
            _ => None,
        });
        self.saved(cx);
        kept.map_or_else(|| "error: no picture with that id".to_owned(), |text| format!("ok {text}"))
    }

    /// Add or Edit Text Description…: asks for the picture's description, as the Mac app's sheet; Save keeps what
    /// was typed, and an empty field removes it.
    pub(crate) fn ask_for_description(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) =
            self.editor.as_ref().and_then(|editor| editor::object(&editor.document, &id)).and_then(|object| {
                match &object.content {
                    CoreEaselContent::Image { image } => Some(image.alt_text.clone().unwrap_or_default()),
                    _ => None,
                }
            })
        else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let (title, placeholder, save) = (
                t("browser.easel.description_title"),
                t("browser.easel.description_placeholder"),
                t("browser.easel.description_save"),
            );
            #[cfg(target_os = "macos")]
            let typed = crate::ui::dialogs::name_prompt(cx, &title, &current, &placeholder, &save).await;
            #[cfg(not(target_os = "macos"))]
            let typed = crate::ui::dialogs::name_prompt_explained(
                cx,
                &title,
                &t("browser.easel.description_message"),
                &current,
                &placeholder,
                &save,
            )
            .await;
            let Some(typed) = typed else { return };
            this.update(cx, |this, cx| {
                let Some(editor) = &mut this.editor else { return };
                editor.set_alt_text(&typed, &id);
                this.saved(cx);
            })
            .ok();
        })
        .detach();
    }

    fn show_share_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        // The Easel is drawn into a picture off screen on every system; Linux has no share picker.
        let items = [
            MenuItem::new(t("browser.share.easel"), true),
            MenuItem::separator(),
            MenuItem::new(ts("browser.easel.share_via"), crate::platform::SHARES),
            MenuItem::new(ts("browser.easel.save_image"), true),
            MenuItem::new(ts("browser.easel.copy_image"), true),
            MenuItem::separator(),
            MenuItem::new(t("browser.easel.export_page"), true),
        ];
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            this.update_in(cx, |this, window, cx| this.share(chosen, window, cx)).ok();
        })
        .detach();
    }

    /// The share menu's choice: the system's share picker for the Easel's picture, a save panel for it, or the
    /// clipboard.
    fn share(&mut self, chosen: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else { return };
        let id = editor.document.id.clone();
        let chosen = match chosen {
            0 => return cx.emit(EaselEvent::ShareLink(id)),
            2..=4 => chosen - 2,
            _ => {
                let title = easels::title(&editor.document);
                crate::ui::easel_export::export_page(id, &title, window, cx);
                return;
            }
        };
        let Some(png) = self.picture_png(window, cx) else { return };
        let Some(title) = self.editor.as_ref().map(|editor| easels::title(&editor.document)) else { return };
        let name = format!("{}.png", title.replace('/', "-"));
        match chosen {
            0 => {
                let path = std::env::temp_dir().join(&name);
                if std::fs::write(&path, &png).is_err() {
                    return;
                }
                let url = format!("file://{}", path.to_string_lossy().replace('%', "%25").replace(' ', "%20"));
                crate::platform::share(window, self.share_bounds.get(), &url);
            }
            1 => {
                let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
                let directory = std::env::var_os(home).map(std::path::PathBuf::from).unwrap_or_default();
                let panel = crate::ui::dialogs::FilePanel { types: &["public.png"], title: "", message: "" };
                let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &directory);
                cx.spawn(async move |_, _| {
                    if let Some(path) = chosen.await {
                        std::fs::write(path, png).ok();
                    }
                })
                .detach();
            }
            _ => cx.write_to_clipboard(ClipboardItem {
                entries: vec![ClipboardEntry::Image(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png))],
            }),
        }
    }

    /// The whole Easel as a PNG 2000 pixels wide, down to 40 points past its last object and 300 points at least, in
    /// the window's appearance, as AppKit's `BrowserEaselRenderer.image` draws it.
    pub(crate) fn picture_png(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Vec<u8>> {
        /// The largest side a picture drawn on the GPU may have.
        const MAX_PIXELS: f32 = 16384.;
        let document = self.document()?.clone();
        for name in image_names(&document) {
            self.image(name);
        }
        let images = self.images.clone();
        let dark = Theme::for_window(window).dark;
        let width = core::easel_width() as f32;
        let height = (easels::content_bottom(&document) + 40.).max(300.) as f32;
        let scale_factor = (2000. / width).min(MAX_PIXELS / height);
        let image = window
            .render_element_to_image(size(px(width), px(height)), scale_factor, cx, move |_, _| {
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.paint_quad(fill(bounds, background(dark)));
                        paint_objects(&document, &images, bounds.origin, 1., dark, None, None, window, cx);
                    },
                )
                .size_full()
                .into_any_element()
            })
            .inspect_err(|error| log::warn!("could not draw the Easel into a picture: {error:#}"))
            .ok()?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(crate::ui::rgba_picture(image)?)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        Some(png)
    }

    // MARK: Painting

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.origin = bounds.origin;
        let Some(document) = self.document().cloned() else { return };
        let dark = Theme::for_window(window).dark;
        let scale = self.scale();
        let origin = bounds.origin;
        let typing_id = self.typing.as_ref().map(|typing| typing.id.clone());
        let selected = self.editor.as_ref().and_then(|editor| editor.selected().map(str::to_owned));
        let selection = self.editor.as_ref().map(|editor| editor.selection().to_vec()).unwrap_or_default();
        let ink = ink(document.palette, dark);
        for name in image_names(&document) {
            self.image(name);
        }
        paint_objects(
            &document,
            &self.images,
            origin,
            scale,
            dark,
            typing_id.as_deref(),
            selected.as_deref(),
            window,
            cx,
        );
        // The objects, with room for their outlines and handles, that reach into a corner of what shows.
        let shown = window.content_mask().bounds;
        let frames: Vec<Bounds<Pixels>> =
            document.objects.iter().map(|object| (self.view_rect(object.frame) + origin).dilate(px(6.))).collect();
        self.corner_hits.set(corner_hits(shown, &frames, crate::ui::theme::CONTENT_RADIUS));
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
        if matches!(self.drag, None | Some(Drag::Select) | Some(Drag::Marquee { .. })) {
            if let Some(object) = selected.as_deref().and_then(|id| editor::object(&document, id)) {
                self.paint_selection(object, true, origin, dark, window);
            } else {
                // Several selected objects show their outlines, without handles.
                for object in document.objects.iter().filter(|object| selection.contains(&object.id)) {
                    self.paint_selection(object, false, origin, dark, window);
                }
            }
        }
        if let Some(Drag::Marquee { from, to, .. }) = &self.drag {
            let rect = self.view_rect(rect_between(*from, *to)) + origin;
            if rect.size.width > px(0.) || rect.size.height > px(0.) {
                let tint = selection_color();
                window.paint_quad(fill(rect, Hsla { a: 0.12, ..tint }));
                window.paint_quad(gpui::outline(rect, tint, gpui::BorderStyle::Solid));
            }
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
        // What would overflow the frame shrinks as it is typed.
        let mut typed = text.clone();
        typed.string = typing.text.clone();
        typed.formats = typing.formats.clone();
        let fit = text_fit(&typed, CoreEaselSize { width: frame.width, height: frame.height }, window) as f32;
        let dark = Theme::for_window(window).dark;
        let marks = Marks { formats: &typing.formats, marked: typing.marked.as_ref(), dark };
        let layout = Rc::new(layout_text(text, &typing.text, width, scale * fit, ink, marks, window));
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

    /// The selection's outline, and the handles of the one selected object. A pinch's zoom scales them with the
    /// canvas.
    fn paint_selection(
        &self,
        object: &CoreEaselObject,
        handles: bool,
        origin: Point<Pixels>,
        dark: bool,
        window: &mut Window,
    ) {
        let tint = selection_color();
        let (scale, zoom) = (self.scale(), self.zoom);
        let is_arrow = editor::shape_of(object).is_some_and(|shape| shape.kind == CoreEaselShapeKind::Arrow);
        if !is_arrow || !handles {
            // A 2 pt line along a box 4 pt out from the object, its corners 6 pt round.
            let rect = (self.view_rect(object.frame) + origin).dilate(px(5. * zoom));
            window.paint_quad(gpui::quad(
                rect,
                px(7. * zoom),
                gpui::transparent_black(),
                px(2. * zoom),
                tint,
                gpui::BorderStyle::Solid,
            ));
        }
        if !handles {
            return;
        }
        for (_, at) in self.handle_points(object) {
            let center = origin + point(px(at.x as f32 * scale), px(at.y as f32 * scale));
            let half = px(4.25 * zoom);
            let dot = Bounds::new(center - point(half, half), size(half * 2., half * 2.));
            window.paint_quad(gpui::quad(dot, half, background(dark), px(1.5 * zoom), tint, gpui::BorderStyle::Solid));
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
            let badge = truncated(
                ts("browser.easel.live_badge"),
                px(10.),
                &ui(FontWeight::SEMIBOLD),
                gpui::white(),
                px(200.),
                window,
            );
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

    /// Where a tool's button is, for its tooltip.
    fn tool_tip(&self, text: String) -> impl IntoElement {
        let tips = self.tool_tips.clone();
        canvas(
            move |bounds, _, _| {
                let rect = [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height]
                    .map(|value| f64::from(f32::from(value)));
                tips.borrow_mut().0.push((rect, text));
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// Hands the tools' tooltips to the system once laid out, when they moved or changed: the Mac app's tools
    /// show the system's tooltip, "Select (V)".
    fn tool_tips_applier(&self) -> impl IntoElement {
        let tips = self.tool_tips.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let mut tips = tips.borrow_mut();
                let laid_out = std::mem::take(&mut tips.0);
                if laid_out != tips.1
                    && let Some(view) = crate::platform::native_view(window)
                {
                    // SAFETY: the window's own view, on the main thread.
                    unsafe { openarc_native::commands::set_tool_tips(view, "easel-tools", &laid_out) };
                    tips.1 = laid_out;
                }
            },
        )
        .absolute()
        .size(px(0.))
    }

    fn render_toolbar(&self, dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        self.tool_tips.borrow_mut().0.clear();
        let tool = self.editor.as_ref().map_or(Tool::Pointer, |editor| editor.tool);
        let mut panel = panel("browser.easel.toolbar", dark)
            .role(Role::Toolbar)
            .aria_label(crate::ui::settings::strings::t("browser.easel.tools"))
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
                    title,
                    candidate == tool,
                    dark,
                )
                // The system's tooltip, which AppKit gives as its help too.
                .aria_description(tooltip.clone())
                .child(self.tool_tip(tooltip))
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
                ts("browser.easel.tool.capture"),
                false,
                dark,
            )
            .aria_description(ts("browser.easel.tool.capture"))
            .child(self.tool_tip(crate::ui::settings::t("browser.easel.tool.capture")))
            .left(px(x + 5.))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(EaselEvent::Capture))),
        )
    }

    fn render_share(&self, dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let share_bounds = self.share_bounds.clone();
        panel("browser.easel.share-panel", dark)
            .right(px(PANEL_INSET))
            .w(px(PANEL_HEIGHT))
            .child(
                tool_button(
                    "browser.easel.share".to_owned(),
                    "person.crop.circle.badge.plus",
                    ts("browser.easel.share"),
                    false,
                    dark,
                )
                .aria_description(ts("browser.easel.share"))
                .child(self.tool_tip(crate::ui::settings::t("browser.easel.share")))
                .left(px(3.))
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    let position = event.position();
                    this.show_share_menu(position, window, cx);
                })),
            )
            // Where the panel is, for the share picker to point at.
            .child(canvas(move |bounds, _, _| share_bounds.set(bounds), |_, _, _, _| ()).absolute().inset_0())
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
        // Laid out as at 1x, then grown with a pinch's zoom as the canvas the Mac app's picker sits on.
        let z = self.zoom;
        let rect = self.view_rect(object.frame);
        let (center, top, bottom) =
            (f32::from(rect.center().x) / z, f32::from(rect.top()) / z, f32::from(rect.bottom()) / z);
        let mut x = center - width / 2.;
        let mut y = top - 10. - height;
        if y < 4. {
            y = bottom + 10.;
        }
        x = x.min((f32::from(self.size.width) - width - 4.).max(4.)).max(4.);
        let (x, y, width, height) = (x * z, y * z, width * z, height * z);
        let mut picker = div()
            .id("browser.easel.color-picker")
            .role(Role::Group)
            .aria_label(crate::ui::settings::strings::t("browser.easel.undo.color"))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .rounded(px(8. * z))
            .bg(if dark { gpui::black() } else { gpui::white() })
            .when(!dark, |picker| picker.border_1().border_color(gpui::hsla(0., 0., 0., 0.08)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (row, colors) in core::PICKER_ROWS.iter().enumerate() {
            let row_width = (colors.len() as f32 * DOT_PITCH - (DOT_PITCH - DOT)) * z;
            let start = (width - row_width) / 2.;
            for (column, choice) in colors.iter().copied().enumerate() {
                let fill_color = color(core::color_rgb(choice, palette, dark), 1.);
                let light = {
                    let rgba = gpui::Rgba::from(fill_color);
                    0.299 * rgba.r + 0.587 * rgba.g + 0.114 * rgba.b > 0.6
                };
                let check = (current == Some(choice)).then(|| {
                    let mark = symbol("checkmark", 8. * z, Weight::Bold);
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
                        .left(px(start + column as f32 * DOT_PITCH * z - if dark { 0. } else { 1. }))
                        .top(px((10. + row as f32 * DOT_PITCH) * z - if dark { 0. } else { 1. }))
                        .size(px(DOT * z))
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
                                let Some(id) = editor.selected().map(str::to_owned) else { return };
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
        // Laid out as at 1x, then grown with a pinch's zoom as the canvas the Mac app's menu sits on.
        let z = self.zoom;
        let rect = self.view_rect(object.frame);
        let x = (f32::from(rect.left()) / z - 10. - 28.).max(4.) * z;
        let y = (f32::from(rect.top()) / z - 4.) * z;
        let can_grow = core::step_style(text.style, true).is_some();
        let can_shrink = core::step_style(text.style, false).is_some();
        let tint = label(dark);
        let dim = Hsla { a: tint.a * 0.3, ..tint };
        let glyph = |name: &str, enabled: bool| {
            let mark = symbol(name, 13. * z, Weight::Regular);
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
                .top(px(top * z))
                .w(px(28. * z))
                .h(px(26. * z))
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
            .w(px(28. * z))
            .h(px(84. * z))
            .rounded(px(6. * z))
            .bg(if dark { gpui::black() } else { gpui::white() })
            .when(!dark, |menu| menu.border_1().border_color(gpui::hsla(0., 0., 0., 0.08)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                button("browser.easel.text.larger", ts("browser.easel.text_larger"), 2.)
                    .child(glyph("plus", can_grow))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if can_grow {
                            this.step_text_style(true, window, cx);
                        }
                    })),
            )
            .child(
                button("browser.easel.text.font", ts("browser.easel.text_font"), 29.)
                    .text_size(px(13. * z))
                    .font_family(SERIF_FAMILY)
                    .text_color(tint)
                    .child("Aa")
                    .on_click(cx.listener(|this, _, window, cx| this.cycle_font(window, cx))),
            )
            .child(
                button("browser.easel.text.smaller", ts("browser.easel.text_smaller"), 56.)
                    .child(glyph("minus", can_shrink))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if can_shrink {
                            this.step_text_style(false, window, cx);
                        }
                    })),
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
            .child(crate::ui::settings::strings::t("browser.easel.missing"))
            .into_any_element()
    }
}

#[derive(Clone, Debug)]
enum MenuChoice {
    None,
    OpenPage(String),
    OpenLink(String),
    LinkLive(bool),
    CopyLink(String),
    Live(bool),
    MakeTitle,
    Description,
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

/// A page's answer for its link card, off the main thread: its title, summary and video, and its picture at most
/// 1200 pixels on its long side, as PNG.
fn fetch_link(url: &str) -> Option<(CoreEaselLink, Option<Vec<u8>>)> {
    let html = openarc_native::fetch_page(url, USER_AGENT, "text/html,application/xhtml+xml", "html", 2_000_000)?;
    let page = openarc_core::max_text::page_content(String::from_utf8_lossy(&html).into_owned(), Some(url.to_owned()));
    let picture = page.image_url.as_deref().and_then(|image| {
        let data = openarc_native::fetch_page(image, USER_AGENT, "image/*", "", 8_000_000)?;
        let image = image::load_from_memory(&data).ok()?;
        let image = if image.width().max(image.height()) > 1200 { image.thumbnail(1200, 1200) } else { image };
        let mut png = Vec::new();
        image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        Some(png)
    });
    let link = CoreEaselLink {
        url_string: url.to_owned(),
        title: page.title.unwrap_or_else(|| core::link_host(url.to_owned())),
        summary: page.description,
        file_name: None,
        video_url_string: page.video_url,
        is_live: false,
    };
    Some((link, picture))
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
        let (location, removed) = typing.utf16(&range);
        let length = typing.utf16_len();
        typing.formats = core::formats_after_edit(
            std::mem::take(&mut typing.formats),
            length,
            location,
            removed,
            new_text.encode_utf16().count() as u32,
        );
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
            // The page frame's corners, so what lies behind them shows, the blurred background too.
            .when(self.rounded, |root| root.rounded(theme::CONTENT_RADIUS))
            .font_family(theme::ui_font_family());
        if self.editor.is_none() {
            return root.child(self.render_missing(dark));
        }
        self.sync_live_pages(window, cx);
        let Some(editor) = &self.editor else {
            return root.child(self.render_missing(dark));
        };
        let scale = self.scale();
        let height = self.canvas_height();
        let width = self.size.width * self.zoom;
        // A pinch magnifies each live page as the Mac app magnifies its web view: laid out at 1x, shown larger.
        let zoom = self.zoom;
        for live in self.live_pages.values_mut() {
            if live.scale != zoom {
                live.scale = zoom;
                live.surface.set_scale(zoom, cx);
            }
        }
        // The pictures, texts, captures and link cards for screen readers, as AppKit's accessibility children: a
        // picture by its text description. They draw nothing and take no clicks.
        let readable: Vec<gpui::AnyElement> = self
            .document()
            .map(|document| {
                document
                    .objects
                    .iter()
                    .filter_map(|object| {
                        let (role, label) = match &object.content {
                            CoreEaselContent::Image { image } => {
                                (Role::Image, image.alt_text.clone().unwrap_or_else(|| t("browser.easel.picture")))
                            }
                            CoreEaselContent::Capture { capture } => (Role::Image, capture.title.clone()),
                            CoreEaselContent::Link { link } => (
                                Role::Link,
                                if link.title.is_empty() { link.url_string.clone() } else { link.title.clone() },
                            ),
                            CoreEaselContent::Text { text } if !text.string.is_empty() => {
                                (Role::Label, text.string.clone())
                            }
                            _ => return None,
                        };
                        let rect = self.view_rect(object.frame);
                        let id = SharedString::from(format!("browser.easel.object.{}", object.id));
                        Some(
                            div()
                                .id(id.clone())
                                .role(role)
                                .accessibility_id(id)
                                .aria_label(SharedString::from(label))
                                .absolute()
                                .left(rect.origin.x)
                                .top(rect.origin.y)
                                .w(rect.size.width)
                                .h(rect.size.height)
                                .into_any_element(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Each live link card's page, under its bar.
        let live_pages: Vec<gpui::AnyElement> = self
            .document()
            .map(|document| {
                document
                    .objects
                    .iter()
                    .filter_map(|object| {
                        let live = self.live_pages.get(&object.id)?;
                        let rect = self.view_rect(object.frame);
                        let bar = px(core::LINK_LIVE_BAR_HEIGHT as f32 * scale);
                        Some(
                            div()
                                .absolute()
                                .left(rect.left())
                                .top(rect.top() + bar)
                                .w(rect.size.width / zoom)
                                .h(((rect.size.height - bar) / zoom).max(px(1.)))
                                .child(live.surface.element())
                                .into_any_element(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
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
            // The Edit menu's items, which take the same keys.
            .on_action(cx.listener(|this, _: &text_services::Undo, window, cx| this.undo(false, window, cx)))
            .on_action(cx.listener(|this, _: &text_services::Redo, window, cx| this.undo(true, window, cx)))
            .on_action(cx.listener(|this, _: &text_services::Delete, window, cx| match &this.typing {
                Some(typing) if !typing.selection.is_empty() => this.typing_delete(false, false, window, cx),
                Some(_) => {}
                None => this.delete_selection(cx),
            }))
            .when(typing, |root| {
                root.on_action(cx.listener(|this, _: &text_services::Bold, window, cx| {
                    this.toggle_format(CoreEaselTextFormatKind::Bold, window, cx)
                }))
                .on_action(cx.listener(|this, _: &text_services::Italic, window, cx| {
                    this.toggle_format(CoreEaselTextFormatKind::Italic, window, cx)
                }))
                .on_action(cx.listener(|this, _: &text_services::Underline, window, cx| {
                    this.toggle_format(CoreEaselTextFormatKind::Underline, window, cx)
                }))
            })
            .on_action(cx.listener(|this, _: &text_input::Copy, window, cx| this.copy(false, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Cut, window, cx| this.copy(true, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Paste, window, cx| this.paste(None, window, cx)))
            .on_action(cx.listener(|this, _: &text_input::SelectAll, window, cx| {
                if this.typing.is_none() {
                    this.select_all_objects(window, cx);
                    return;
                }
                this.typing_move(|_| 0, false, cx);
                this.typing_move(|typing| typing.text.len(), true, cx);
            }))
            .on_action(
                cx.listener(|this, _: &Bold, window, cx| this.toggle_format(CoreEaselTextFormatKind::Bold, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Italic, window, cx| {
                this.toggle_format(CoreEaselTextFormatKind::Italic, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Underline, window, cx| {
                this.toggle_format(CoreEaselTextFormatKind::Underline, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Strikethrough, window, cx| {
                this.toggle_format(CoreEaselTextFormatKind::Strikethrough, window, cx)
            }))
            .on_action(cx.listener(|this, _: &LinkText, window, cx| this.link_text(window, cx)))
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
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.pinch(event, cx)))
                    .child(
                        div()
                            .id("browser.easel.canvas")
                            .role(Role::Group)
                            .accessibility_id("browser.easel.canvas")
                            .aria_label(crate::ui::settings::strings::t("browser.easel.canvas_label"))
                            .relative()
                            .w(width)
                            .flex_none()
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
                            // Web addresses dragged in from another app, or a page's link, become link cards there,
                            // 20 points apart, as AppKit's `insertLinks` makes them.
                            .on_drop(cx.listener(|this, links: &gpui::ExternalLinks, _, cx| {
                                let center = this.pointer.unwrap_or_else(|| this.visible_center());
                                this.insert_dropped_links(links, center, cx);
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
                            .children(readable)
                            .children(live_pages)
                            .when(typing, |content| {
                                content.child(div().absolute().size(px(1.)).track_focus(&self.text_focus))
                            })
                            .children(picker)
                            .children(text_menu),
                    ),
            )
            .child(self.render_toolbar(dark, cx))
            .child(self.render_share(dark, cx))
            .child(self.tool_tips_applier())
    }
}

/// Which corners of `shown` (top left, top right, bottom right, bottom left) one of `frames` reaches, within `radius`
/// of the corner.
fn corner_hits(shown: Bounds<Pixels>, frames: &[Bounds<Pixels>], radius: Pixels) -> [bool; 4] {
    let corner = |x: Pixels, y: Pixels| Bounds::new(point(x, y), size(radius, radius));
    let squares = [
        corner(shown.left(), shown.top()),
        corner(shown.right() - radius, shown.top()),
        corner(shown.right() - radius, shown.bottom() - radius),
        corner(shown.left(), shown.bottom() - radius),
    ];
    squares.map(|square| frames.iter().any(|frame| frame.intersects(&square)))
}

#[cfg(test)]
mod corner_tests {
    use super::corner_hits;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn an_object_in_a_corner_of_what_shows_reaches_it() {
        let shown = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(80.)));
        let middle = Bounds::new(point(px(30.), px(30.)), size(px(20.), px(20.)));
        let bottom_right = Bounds::new(point(px(90.), px(70.)), size(px(40.), px(40.)));
        assert_eq!(corner_hits(shown, &[middle], px(6.)), [false; 4]);
        assert_eq!(corner_hits(shown, &[middle, bottom_right], px(6.)), [false, false, true, false]);
    }
}

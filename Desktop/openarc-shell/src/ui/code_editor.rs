//! A plain-text editor of many lines in a monospaced face, as the AppKit interface's code views are a plain
//! `NSTextView`: lines wrap at the view's width, Return starts a line, Tab types a tab, the arrows move by character
//! and line, and the view scrolls to keep the caret in sight. Adapted from the one-line [`super::text_input`]. With a
//! family of its own and `submits` it is a message field instead, as the chat's: Return sends, Shift-Return and
//! Option-Return start a line.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, SharedString, Style, TextRun, UTF16Selection, Window, WrappedLine,
    actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

actions!(
    code_editor,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        LineStart,
        LineEnd,
        Paste,
        Cut,
        Copy,
        Newline,
        LineBreak,
        Tab
    ]
);

const KEY_CONTEXT: &str = "CodeEditor";

#[derive(Clone, Debug, PartialEq)]
pub enum CodeEditorEvent {
    Changed,
    /// Return in a field that `submits`.
    Submitted,
    /// The editor lost the keyboard.
    Blurred,
}

pub struct CodeEditor {
    focus_handle: FocusHandle,
    content: String,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    /// Each paragraph's wrapped layout and its top, from the last paint.
    layout: Vec<(Range<usize>, WrappedLine, Pixels)>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll: Pixels,
    is_selecting: bool,
    font_size: Pixels,
    line_height: Pixels,
    /// Text inset from the view's edges: horizontal and vertical.
    inset: (Pixels, Pixels),
    pub text_color: Hsla,
    pub selection_color: Hsla,
    pub cursor_color: Hsla,
    /// Its accessibility identifier and name.
    pub accessibility: Option<(SharedString, SharedString)>,
    /// The face it draws in; the monospaced one when `None`.
    pub font_family: Option<SharedString>,
    /// Return sends (`CodeEditorEvent::Submitted`) instead of starting a line.
    pub submits: bool,
    /// Counts the text's edits, so a key the system's text input left alone can be told from one it typed.
    edits: u64,
}

impl EventEmitter<CodeEditorEvent> for CodeEditor {}

impl CodeEditor {
    pub fn new(text: &str, font_size: f32, inset: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        cx.on_blur(&focus_handle, window, |_, _, cx| cx.emit(CodeEditorEvent::Blurred)).detach();
        // Focused from elsewhere (accessibility), its window takes the keys, as a text view's does.
        cx.on_focus(&focus_handle, window, |_, window, _| {
            if !window.is_window_active() {
                window.activate_window();
            }
        })
        .detach();
        Self {
            focus_handle,
            content: text.to_owned(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            layout: Vec::new(),
            last_bounds: None,
            scroll: px(0.),
            is_selecting: false,
            font_size: px(font_size),
            // The monospaced system face's line at 12 pt is 14 pt high in a text view.
            line_height: px((font_size * 1.17).round()),
            inset: (px(inset.0), px(inset.1)),
            text_color: gpui::black(),
            selection_color: gpui::hsla(0.6, 0.8, 0.6, 0.35),
            cursor_color: gpui::black(),
            accessibility: None,
            font_family: None,
            submits: false,
            edits: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replaces the text, the caret at its end.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.content = text.to_owned();
        self.selected_range = text.len()..text.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll = px(0.);
        self.edits += 1;
        cx.emit(CodeEditorEvent::Changed);
        cx.notify();
    }

    /// Insert speech at the caret, replacing the selection without disturbing the rest of the draft.
    pub fn insert_dictation(&mut self, text: &str, cx: &mut Context<Self>) {
        let range = self.selected_range.clone();
        let value = dictation_text(&self.content[..range.start], text);
        let end = range.start + value.len();
        self.content.replace_range(range, &value);
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.edits += 1;
        cx.emit(CodeEditorEvent::Changed);
        cx.notify();
    }

    /// The height of a line.
    pub fn line_height(&self) -> Pixels {
        self.line_height
    }

    pub fn set_line_height(&mut self, height: f32) {
        self.line_height = px(height);
    }

    /// The text's height in the last layout, a line at least.
    pub fn content_height(&self) -> Pixels {
        self.layout
            .last()
            .map_or(self.line_height, |(_, line, top)| *top + line.size(self.line_height).height.max(self.line_height))
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.reveal_cursor();
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.reveal_cursor();
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).rev().find_map(|(index, _)| (index < offset).then_some(index)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    /// Where `offset` sits in the last layout, from the text's top left.
    fn position_of(&self, offset: usize) -> Option<Point<Pixels>> {
        let (range, line, top) =
            self.layout.iter().find(|(range, _, _)| range.start <= offset && offset <= range.end)?;
        let position = line.position_for_index(offset - range.start, self.line_height)?;
        Some(point(position.x, *top + position.y))
    }

    /// The offset nearest a point from the text's top left.
    fn offset_at(&self, at: Point<Pixels>) -> usize {
        let Some(index) = self.layout.iter().rposition(|(_, _, top)| *top <= at.y).or(Some(0)) else { return 0 };
        let Some((range, line, top)) = self.layout.get(index) else { return self.content.len() };
        let local = point(at.x.max(px(0.)), at.y - *top);
        let found = line.closest_index_for_position(local, self.line_height).unwrap_or_else(|index| index);
        (range.start + found).min(range.end)
    }

    /// The offset a line up or down from the caret, at its x.
    fn vertical(&self, down: bool) -> usize {
        let cursor = self.cursor_offset();
        let Some(position) = self.position_of(cursor) else { return cursor };
        let y = if down { position.y + self.line_height } else { position.y - self.line_height };
        if y < px(0.) {
            return 0;
        }
        let bottom = self.layout.last().map_or(px(0.), |(_, line, top)| *top + line.size(self.line_height).height);
        if y >= bottom {
            return self.content.len();
        }
        self.offset_at(point(position.x, y + self.line_height / 2.))
    }

    /// Scrolls so the caret shows.
    fn reveal_cursor(&mut self) {
        let Some(bounds) = self.last_bounds else { return };
        let Some(position) = self.position_of(self.cursor_offset()) else { return };
        let visible = bounds.size.height - self.inset.1 * 2.;
        if position.y < self.scroll {
            self.scroll = position.y;
        } else if position.y + self.line_height > self.scroll + visible {
            self.scroll = position.y + self.line_height - visible;
        }
    }

    fn line_start(&self, offset: usize) -> usize {
        self.content[..offset].rfind('\n').map_or(0, |index| index + 1)
    }

    fn line_end(&self, offset: usize) -> usize {
        self.content[offset..].find('\n').map_or(self.content.len(), |index| offset + index)
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let previous = self.previous_boundary(self.cursor_offset());
            if previous == self.cursor_offset() {
                return;
            }
            self.select_to(previous, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if next == self.cursor_offset() {
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected_range.is_empty() {
            self.previous_boundary(self.cursor_offset())
        } else {
            self.selected_range.start
        };
        self.move_to(to, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected_range.is_empty() {
            self.next_boundary(self.cursor_offset())
        } else {
            self.selected_range.end
        };
        self.move_to(to, window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.vertical(false);
        self.move_to(to, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.vertical(true);
        self.move_to(to, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.vertical(false), window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.vertical(true), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn line_start_action(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_start(self.cursor_offset()), window, cx);
    }

    fn line_end_action(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_end(self.cursor_offset()), window, cx);
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.submits {
            cx.emit(CodeEditorEvent::Submitted);
            return;
        }
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn line_break(&mut self, _: &LineBreak, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\t", window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_owned()));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    /// Types `text` at the caret, as the system's text input does.
    pub fn type_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        let offset = self.offset_for_mouse(event.position);
        if event.modifiers.shift {
            self.select_to(offset, window, cx);
        } else {
            self.move_to(offset, window, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let offset = self.offset_for_mouse(event.position);
            self.select_to(offset, window, cx);
        }
    }

    /// A printable key types its character when the system's text input does not, as in a panel of an app in the
    /// background (macOS): after the key, unless the text changed by then. Windows sends the character after the
    /// key, which the fallback would type a second time.
    fn on_key_down(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.function || modifiers.alt || self.marked_range.is_some()
        {
            return;
        }
        let Some(typed) = keystroke.key_char.clone().filter(|typed| typed.chars().all(|c| !c.is_control())) else {
            return;
        };
        let edits = self.edits;
        // On the next turn of the run loop: the system's text input handles the key after this listener returns.
        cx.spawn_in(window, async move |this, cx| {
            this.update_in(cx, |this, window, cx| {
                if this.edits == edits {
                    this.replace_text_in_range(None, &typed, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.last_bounds else { return };
        let delta = event.delta.pixel_delta(self.line_height).y;
        let content = self.layout.last().map_or(px(0.), |(_, line, top)| *top + line.size(self.line_height).height);
        let most = (content - (bounds.size.height - self.inset.1 * 2.)).max(px(0.));
        self.scroll = (self.scroll - delta).clamp(px(0.), most);
        cx.notify();
    }

    fn offset_for_mouse(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.last_bounds else { return 0 };
        let local = position - bounds.origin - point(self.inset.0, self.inset.1) + point(px(0.), self.scroll);
        self.offset_at(local)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for character in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += character.len_utf16();
            utf8 += character.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())].encode_utf16().count()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

impl EntityInputHandler for CodeEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn set_selected_text_range(&mut self, range_utf16: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.content.replace_range(range.clone(), new_text);
        self.edits += 1;
        let end = range.start + new_text.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(CodeEditorEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range| self.range_from_utf16(range))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.content.replace_range(range.clone(), new_text);
        self.edits += 1;
        self.marked_range = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let start = self.offset_to_utf16(range.start);
        let length = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(&(start + selected.start.min(length)..start + selected.end.min(length)))
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(CodeEditorEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let start = self.position_of(range.start)?;
        let origin = bounds.origin + point(self.inset.0, self.inset.1 - self.scroll);
        Some(Bounds::new(origin + start, size(px(1.), self.line_height)))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let offset = self.offset_for_mouse(at);
        Some(self.offset_to_utf16(offset))
    }
}

struct CodeElement {
    editor: Entity<CodeEditor>,
}

impl Element for CodeElement {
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
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.editor.update(cx, |editor, _| {
            let family = editor.font_family.clone().unwrap_or(super::easel_editor::MONO_FAMILY.into());
            let font = gpui::font(family);
            let width = (bounds.size.width - editor.inset.0 * 2.).max(px(1.));
            let mut layout = Vec::new();
            let mut top = px(0.);
            let mut start = 0;
            for paragraph in editor.content.split('\n') {
                let range = start..start + paragraph.len();
                start = range.end + 1;
                let run = TextRun {
                    len: paragraph.len(),
                    font: font.clone(),
                    color: editor.text_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window
                    .text_system()
                    .shape_text(SharedString::from(paragraph.to_owned()), editor.font_size, &[run], Some(width), None)
                    .ok()
                    .and_then(|mut lines| lines.pop())
                    .unwrap_or_default();
                let height = shaped.size(editor.line_height).height.max(editor.line_height);
                layout.push((range, shaped, top));
                top += height;
            }
            editor.layout = layout;
            editor.last_bounds = Some(bounds);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        let focused = focus_handle.is_focused(window) && window.is_window_active();
        // The layout leaves the editor while it paints, as painting needs the app.
        let (origin, line_height, rows, cursor, selection_color, cursor_color, lines) =
            self.editor.update(cx, |editor, _| {
                let origin = bounds.origin + point(editor.inset.0, editor.inset.1 - editor.scroll);
                let selection = editor.selected_range.clone();
                let rows: Vec<(Point<Pixels>, Point<Pixels>)> = if selection.is_empty() {
                    Vec::new()
                } else {
                    editor
                        .layout
                        .iter()
                        .filter(|(range, _, _)| range.start <= selection.end && selection.start <= range.end)
                        .filter_map(|(range, _, _)| {
                            let from = editor.position_of(selection.start.max(range.start))?;
                            let to = editor.position_of(selection.end.min(range.end))?;
                            Some((from, to))
                        })
                        .collect()
                };
                let cursor = selection.is_empty().then(|| editor.position_of(editor.cursor_offset())).flatten();
                (
                    origin,
                    editor.line_height,
                    rows,
                    cursor,
                    editor.selection_color,
                    editor.cursor_color,
                    std::mem::take(&mut editor.layout),
                )
            });
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for (from, to) in rows {
                // A selection over wrapped rows fills each row from its start to the next row's.
                let mut y = from.y;
                while y <= to.y {
                    let left = if y == from.y { from.x } else { px(0.) };
                    let right = if y == to.y { to.x } else { bounds.size.width };
                    window.paint_quad(fill(
                        Bounds::new(origin + point(left, y), size((right - left).max(px(0.)), line_height)),
                        selection_color,
                    ));
                    y += line_height;
                }
            }
            for (_, line, top) in &lines {
                line.paint(origin + point(px(0.), *top), line_height, gpui::TextAlign::Left, None, window, cx).ok();
            }
            if focused && let Some(cursor) = cursor {
                window.paint_quad(fill(Bounds::new(origin + cursor, size(px(1.), line_height)), cursor_color));
            }
        });
        self.editor.update(cx, |editor, _| editor.layout = lines);
    }
}

impl Render for CodeEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, label) = self.accessibility.clone().unwrap_or_else(|| ("code-editor".into(), "".into()));
        div()
            .id(id.clone())
            .role(gpui::Role::MultilineTextInput)
            .accessibility_id(id)
            .aria_label(label)
            .aria_value(self.content.clone())
            .size_full()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::line_start_action))
            .on_action(cx.listener(Self::line_end_action))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::line_break))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(CodeElement { editor: cx.entity() })
    }
}

impl Focusable for CodeEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The editor's key bindings; `primary` is "cmd" on macOS and "ctrl" elsewhere.
pub fn key_bindings(primary: &str) -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    let context = Some(KEY_CONTEXT);
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new(super::keys(format!("{primary}-a")), SelectAll, context),
        KeyBinding::new(super::keys(format!("{primary}-v")), Paste, context),
        KeyBinding::new(super::keys(format!("{primary}-c")), Copy, context),
        KeyBinding::new(super::keys(format!("{primary}-x")), Cut, context),
        KeyBinding::new("home", LineStart, context),
        KeyBinding::new("end", LineEnd, context),
        KeyBinding::new("enter", Newline, context),
        KeyBinding::new("shift-enter", LineBreak, context),
        KeyBinding::new("alt-enter", LineBreak, context),
        KeyBinding::new("tab", Tab, context),
    ];
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new("cmd-left", LineStart, context));
        bindings.push(KeyBinding::new("cmd-right", LineEnd, context));
    }
    bindings
}

fn dictation_text(before: &str, text: &str) -> String {
    if before.is_empty() || before.ends_with(char::is_whitespace) { text.to_owned() } else { format!(" {text}") }
}

#[test]
fn speech_spacing_uses_the_text_before_the_caret() {
    assert_eq!(dictation_text("", "hello"), "hello");
    assert_eq!(dictation_text("привет", "мир"), " мир");
    assert_eq!(dictation_text("hello\n", "there"), "there");
}

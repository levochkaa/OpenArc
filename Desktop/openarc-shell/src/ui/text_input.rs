//! A one-line text field with the platform's input methods, adapted from GPUI's `input` example
//! (Zed Industries, Apache-2.0).

use std::ops::Range;

use super::text_edit::{EditKind, History, Motion, TextEdit, WordEnd};
use gpui::{
    App, Bounds, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, Hsla, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PaintQuad, Pixels, Point, ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window,
    actions, div, fill, point, prelude::*, px, relative, size,
};

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Confirm,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        SelectLineStart,
        SelectLineEnd,
        /// Up and Control-P: a one-line field's caret goes to its start on the Mac; a list over the field takes it
        /// first (`capture_action`) to select its row above.
        MoveUp,
        /// Down and Control-N: the field's end on the Mac, or the row below.
        MoveDown,
        SelectUp,
        SelectDown,
        /// Command-Up and Command-Down on the Mac, Control-Home and Control-End elsewhere: the text's start and end.
        DocumentStart,
        DocumentEnd,
        SelectDocumentStart,
        SelectDocumentEnd,
        DeleteWordBackward,
        DeleteWordForward,
        DeleteToLineStart,
        DeleteBackwardDecomposing,
        KillToEnd,
        Yank,
        Transpose,
        /// Control-O, `insertNewlineIgnoringFieldEditor:`: a one-line field takes no line break; the command bar
        /// opens its row, as AppKit's does.
        OpenLine,
    ]
);

/// A step Undo goes back to: the text (the caret goes after what comes back, `restore`).
#[derive(Clone)]
struct Snapshot {
    content: SharedString,
}

/// The key context of every text field, for key bindings.
pub const KEY_CONTEXT: &str = "TextInput";

#[derive(Clone, Debug, PartialEq)]
pub enum TextInputEvent {
    Changed { deleted: bool },
    Confirmed,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    caret_hidden: bool,
    caret_timer: Option<gpui::Task<()>>,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// Distance from the beginning of the shaped line to the left edge of the field.
    scroll_x: Pixels,
    is_selecting: bool,
    /// A drag after a double click grows the selection by words from the word clicked; after a triple, the line.
    drag_origin: Option<(Range<usize>, Granularity)>,
    history: History<Snapshot>,
    /// A paste in progress: what it types is not typing.
    pasting: bool,
    pub text_color: Hsla,
    pub placeholder_color: Hsla,
    pub selection_color: Hsla,
    pub cursor_color: Hsla,
    /// Text too long for the field ends with an ellipsis while the field is not being edited, as AppKit's borderless
    /// fields truncate their tail.
    pub truncates: bool,
    /// A secure field, as `NSSecureTextField`: each character shows as a bullet, and nothing copies out of it.
    pub secure: bool,
    /// What the field is to accessibility and to `openarc ui`, where no element around it says so.
    named: Option<(SharedString, SharedString)>,
}

/// What a drag selects by, after the click that started it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Granularity {
    Word,
    Line,
}

/// The bullet a secure field shows for each character.
const BULLET: char = '\u{2022}';

// The input method addresses the original string in UTF-16 code units. In particular,
// a supplementary character needs two placeholders here but just one bullet on screen.
fn ime_text(text: &str, secure: bool) -> String {
    if secure { BULLET.to_string().repeat(text.encode_utf16().count()) } else { text.to_owned() }
}

// Ctrl-K deletes as usual in a secure field, without publishing its contents to Ctrl-Y in other fields.
fn kill_to_end(edit: &mut TextEdit, secure: bool) -> bool {
    if secure { edit.delete(Motion::LineEnd, WordEnd::PLATFORM) } else { edit.kill_to_end() }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            caret_hidden: false,
            caret_timer: None,
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.),
            is_selecting: false,
            drag_origin: None,
            history: History::default(),
            pasting: false,
            secure: false,
            text_color: gpui::black(),
            placeholder_color: gpui::hsla(0., 0., 0., 0.35),
            selection_color: gpui::hsla(0.6, 0.8, 0.6, 0.35),
            cursor_color: gpui::hsla(0.6, 0.8, 0.55, 1.),
            truncates: false,
            named: None,
        }
    }

    /// Names the field for accessibility and `openarc ui`; an empty `label` leaves the placeholder to say what it is.
    pub fn name(&mut self, id: impl Into<SharedString>, label: impl Into<SharedString>) {
        self.named = Some((id.into(), label.into()));
    }

    // Typing or moving the insertion point starts a fresh visible interval.
    fn restart_caret(&mut self, cx: &mut Context<Self>) {
        self.caret_timer = None;
        self.caret_hidden = false;
        cx.notify();
    }

    // Arm just one tick per paint. A field that leaves the view tree cannot keep waking the window.
    fn paint_caret(&mut self, active: bool, cx: &mut Context<Self>) -> bool {
        if !active {
            self.caret_timer = None;
            self.caret_hidden = false;
            return false;
        }
        if self.caret_timer.is_none() {
            self.caret_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                this.update(cx, |input, cx| {
                    input.caret_hidden = !input.caret_hidden;
                    input.caret_timer = None;
                    cx.notify();
                })
                .ok();
            }));
        }
        !self.caret_hidden
    }

    pub(super) fn has_marked_text(&self) -> bool {
        self.marked_range.is_some()
    }

    pub(super) fn set_placeholder(&mut self, placeholder: String) {
        self.placeholder = placeholder.into();
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Shows `text` in the field with the caret after it, without telling the field's owner: what a field shows for
    /// the row its list selects, which the owner keeps apart from what was typed.
    pub fn show_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.history.end_run();
        self.content = text.into();
        self.marked_range = None;
        self.selection_reversed = false;
        self.selected_range = self.content.len()..self.content.len();
        self.restart_caret(cx);
    }

    /// Shows `text` with what follows its first `from` bytes selected, without telling the field's owner: the
    /// address a field completes the typed text to, the part it adds selected so the next key replaces it.
    pub fn show_completion(&mut self, text: String, from: usize, cx: &mut Context<Self>) {
        self.history.end_run();
        let edit = TextEdit::completion(text, from);
        self.content = edit.text.into();
        self.marked_range = None;
        self.selection_reversed = edit.reversed;
        self.selected_range = edit.selection;
        // Discard the previous preview's offset. Prepaint scrolls only as far as the typed prefix needs.
        self.scroll_x = px(0.);
        self.restart_caret(cx);
    }

    /// Replaces the text; `select_all` selects it, as the address bar does with the current address.
    pub fn set_text(&mut self, text: impl Into<SharedString>, select_all: bool, cx: &mut Context<Self>) {
        // Text set from outside starts the field's history over, as setting an `NSTextField`'s value does.
        self.history.clear();
        self.content = text.into();
        self.marked_range = None;
        self.selection_reversed = false;
        self.selected_range = if select_all { 0..self.content.len() } else { self.content.len()..self.content.len() };
        cx.emit(TextInputEvent::Changed { deleted: false });
        self.restart_caret(cx);
    }

    /// The whole text selected, as a field that gets the keyboard back shows it: typing replaces it.
    pub fn select_whole(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.history.end_run();
        self.restart_caret(cx);
    }

    fn edit_state(&self) -> TextEdit {
        TextEdit {
            text: self.content.to_string(),
            selection: self.selected_range.clone(),
            reversed: self.selection_reversed,
        }
    }

    /// Moves the caret or the selection as `change` does to the field's state, ending an undo step's run.
    fn change_selection(&mut self, change: impl FnOnce(&mut TextEdit), window: &Window, cx: &mut Context<Self>) {
        let mut edit = self.edit_state();
        change(&mut edit);
        self.selected_range = edit.selection;
        self.selection_reversed = edit.reversed;
        self.history.end_run();
        window.notify_text_selection_changed(&self.focus_handle);
        self.restart_caret(cx);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { content: self.content.clone() }
    }

    /// Keeps the text before an edit of `kind` for Undo, unless it continues the run of the edit before.
    fn record(&mut self, kind: EditKind) {
        let before = self.snapshot();
        self.history.record(|| before, kind);
    }

    /// Applies an edit to the field's state; when it changed the text, it is an undo step and the owner hears of it.
    fn apply_edit(
        &mut self,
        kind: EditKind,
        change: impl FnOnce(&mut TextEdit) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut edit = self.edit_state();
        if !change(&mut edit) {
            return;
        }
        self.record(kind);
        self.content = edit.text.into();
        self.selected_range = edit.selection;
        self.selection_reversed = edit.reversed;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed { deleted: matches!(kind, EditKind::Deleting | EditKind::Cut) });
        self.restart_caret(cx);
    }

    /// Puts a step of the history back, the caret after what came back, as `NSTextView` leaves it.
    fn restore(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let caret = super::text_edit::caret_after_restore(&self.content, &snapshot.content);
        self.content = snapshot.content;
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed { deleted: false });
        self.restart_caret(cx);
    }

    fn undo(&mut self, _: &crate::ui::text_services::Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.history.undo(self.snapshot()) {
            self.restore(snapshot, window, cx);
        }
    }

    fn redo(&mut self, _: &crate::ui::text_services::Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.history.redo(self.snapshot()) {
            self.restore(snapshot, window, cx);
        }
    }

    fn motion(&mut self, motion: Motion, window: &Window, cx: &mut Context<Self>) {
        self.change_selection(|edit| edit.apply_motion(motion, WordEnd::PLATFORM), window, cx);
    }

    fn selection(&mut self, motion: Motion, window: &Window, cx: &mut Context<Self>) {
        self.change_selection(|edit| edit.apply_selection(motion, WordEnd::PLATFORM), window, cx);
    }

    fn deletion(&mut self, motion: Motion, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_edit(EditKind::Deleting, |edit| edit.delete(motion, WordEnd::PLATFORM), window, cx);
    }

    /// The text commands a field takes from its keys (`key_bindings`).
    fn editing_actions(root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let mac = cfg!(target_os = "macos");
        root.on_action(cx.listener(|this, _: &Left, window, cx| this.motion(Motion::Left, window, cx)))
            .on_action(cx.listener(|this, _: &Right, window, cx| this.motion(Motion::Right, window, cx)))
            .on_action(cx.listener(|this, _: &WordLeft, window, cx| this.motion(Motion::WordLeft, window, cx)))
            .on_action(cx.listener(|this, _: &WordRight, window, cx| this.motion(Motion::WordRight, window, cx)))
            .on_action(cx.listener(|this, _: &Home, window, cx| this.motion(Motion::LineStart, window, cx)))
            .on_action(cx.listener(|this, _: &End, window, cx| this.motion(Motion::LineEnd, window, cx)))
            .on_action(cx.listener(|this, _: &DocumentStart, window, cx| this.motion(Motion::LineStart, window, cx)))
            .on_action(cx.listener(|this, _: &DocumentEnd, window, cx| this.motion(Motion::LineEnd, window, cx)))
            .on_action(cx.listener(move |this, _: &MoveUp, window, cx| {
                // A one-line field's Up goes to its start in AppKit; elsewhere it does nothing in the field.
                if mac { this.motion(Motion::LineStart, window, cx) } else { cx.propagate() }
            }))
            .on_action(cx.listener(
                move |this, _: &MoveDown, window, cx| {
                    if mac { this.motion(Motion::LineEnd, window, cx) } else { cx.propagate() }
                },
            ))
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| this.selection(Motion::Left, window, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| this.selection(Motion::Right, window, cx)))
            .on_action(cx.listener(|this, _: &SelectWordLeft, window, cx| this.selection(Motion::WordLeft, window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectWordRight, window, cx| this.selection(Motion::WordRight, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectLineStart, window, cx| this.selection(Motion::LineStart, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectLineEnd, window, cx| this.selection(Motion::LineEnd, window, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, window, cx| this.selection(Motion::LineStart, window, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, window, cx| this.selection(Motion::LineEnd, window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectDocumentStart, window, cx| this.selection(Motion::LineStart, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectDocumentEnd, window, cx| this.selection(Motion::LineEnd, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Backspace, window, cx| this.deletion(Motion::Left, window, cx)))
            .on_action(cx.listener(|this, _: &Delete, window, cx| this.deletion(Motion::Right, window, cx)))
            .on_action(
                cx.listener(|this, _: &DeleteWordBackward, window, cx| this.deletion(Motion::WordLeft, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &DeleteWordForward, window, cx| this.deletion(Motion::WordRight, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &DeleteToLineStart, window, cx| this.deletion(Motion::LineStart, window, cx)),
            )
            .on_action(cx.listener(|this, _: &DeleteBackwardDecomposing, window, cx| {
                this.apply_edit(EditKind::Deleting, TextEdit::delete_decomposing, window, cx)
            }))
            .on_action(cx.listener(|this, _: &KillToEnd, window, cx| {
                let secure = this.secure;
                this.apply_edit(EditKind::Cut, |edit| kill_to_end(edit, secure), window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Yank, window, cx| this.apply_edit(EditKind::Other, TextEdit::yank, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Transpose, window, cx| {
                this.apply_edit(EditKind::Other, TextEdit::transpose, window, cx)
            }))
            .on_action(cx.listener(|_, _: &OpenLine, _, _| {}))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::select_all))
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        let length = self.content.len();
        self.change_selection(
            |edit| {
                edit.selection = 0..length;
                edit.reversed = false;
            },
            window,
            cx,
        );
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextInputEvent::Confirmed);
    }

    /// Edit ▸ Transformations: the selection, or the word the caret is in, in capitals, lowercase or capitalized.
    fn transform(&mut self, transformation: crate::ui::text_services::Transformation, cx: &mut Context<Self>) {
        let range = crate::ui::text_services::transformation_range(&self.content, self.selected_range.clone());
        if range.is_empty() {
            return;
        }
        let changed = transformation.apply(&self.content[range.clone()]);
        self.record(EditKind::Other);
        self.content = format!("{}{changed}{}", &self.content[..range.start], &self.content[range.end..]).into();
        self.selected_range = range.start..range.start + changed.len();
        self.marked_range = None;
        cx.emit(TextInputEvent::Changed { deleted: false });
        self.restart_caret(cx);
    }

    /// The Edit menu's text commands a field takes: Delete, Paste and Match Style, Transformations and Speech.
    fn text_service_actions(root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        use crate::ui::text_services::{self as services, Transformation};
        root.on_action(cx.listener(|this, _: &services::Delete, window, cx| {
            this.apply_edit(
                EditKind::Deleting,
                |edit| !edit.selection.is_empty() && edit.delete(Motion::Left, WordEnd::End),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &services::PasteAndMatchStyle, window, cx| this.paste(&Paste, window, cx)))
        .on_action(cx.listener(|this, _: &services::UppercaseWord, _, cx| this.transform(Transformation::Upper, cx)))
        .on_action(cx.listener(|this, _: &services::LowercaseWord, _, cx| this.transform(Transformation::Lower, cx)))
        .on_action(
            cx.listener(|this, _: &services::CapitalizeWord, _, cx| this.transform(Transformation::Capitalize, cx)),
        )
        .on_action(cx.listener(|this, _: &services::StartSpeaking, _, _| {
            let text = if this.selected_range.is_empty() {
                &this.content[..]
            } else {
                &this.content[this.selected_range.clone()]
            };
            openarc_native::commands::start_speaking(text);
        }))
        .on_action(cx.listener(|_, _: &services::StopSpeaking, _, _| openarc_native::commands::stop_speaking()))
    }

    /// A click places the caret (Shift extends the selection), a double click selects the word and a triple click
    /// the line, as in an `NSTextField`; a drag after one selects by the same unit.
    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = true;
        self.history.end_run();
        let index = self.index_for_mouse_position(event.position);
        match event.click_count {
            2 if !self.secure => {
                let word = self.edit_state().word_range_at(index);
                self.drag_origin = Some((word.clone(), Granularity::Word));
                self.select_range(word, window, cx);
            }
            2.. => {
                self.drag_origin = Some((0..self.content.len(), Granularity::Line));
                self.select_range(0..self.content.len(), window, cx);
            }
            _ => {
                self.drag_origin = None;
                if event.modifiers.shift {
                    self.select_to(index, window, cx);
                } else {
                    self.move_to(index, window, cx)
                }
            }
        }
    }

    fn select_range(&mut self, range: Range<usize>, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = range;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        self.restart_caret(cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_selecting {
            return;
        }
        let index = self.index_for_mouse_position(event.position);
        match self.drag_origin.clone() {
            Some((origin, Granularity::Word)) => {
                let word = self.edit_state().word_range_at(index);
                let reversed = word.start < origin.start;
                self.selected_range = origin.start.min(word.start)..origin.end.max(word.end);
                self.selection_reversed = reversed;
                window.notify_text_selection_changed(&self.focus_handle);
                self.restart_caret(cx);
            }
            Some((_, Granularity::Line)) => {}
            None => self.select_to(index, window, cx),
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = crate::ui::settings::clipboard_text(cx) {
            self.record(EditKind::Other);
            self.pasting = true;
            self.replace_text_in_range(None, &text.replace('\n', " "), window, cx);
            self.pasting = false;
        }
    }

    fn shown_text(&self) -> SharedString {
        if self.secure { BULLET.to_string().repeat(self.content.chars().count()).into() } else { self.content.clone() }
    }

    /// The shown text's offset of the text's `offset`: a bullet's for each character before it in a secure field.
    fn shown_offset(&self, offset: usize) -> usize {
        if self.secure {
            self.content[..offset.min(self.content.len())].chars().count() * BULLET.len_utf8()
        } else {
            offset
        }
    }

    /// The text's offset of the shown text's `offset`.
    fn content_offset(&self, offset: usize) -> usize {
        if !self.secure {
            return offset;
        }
        let characters = offset / BULLET.len_utf8();
        self.content.char_indices().nth(characters).map_or(self.content.len(), |(index, _)| index)
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.secure {
            crate::ui::page_link::copy_plain(self.content[self.selected_range.clone()].to_string(), cx);
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.secure {
            crate::ui::page_link::copy_plain(self.content[self.selected_range.clone()].to_string(), cx);
            self.apply_edit(EditKind::Cut, |edit| edit.delete(Motion::Left, WordEnd::End), window, cx);
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        self.restart_caret(cx)
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        self.content_offset(line.closest_index_for_x(position.x - bounds.left() + self.scroll_x))
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        self.restart_caret(cx)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for character in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += character.len_utf16();
            utf8_offset += character.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for character in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += character.len_utf8();
            utf16_offset += character.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(ime_text(self.content.get(range)?, self.secure))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn set_selected_text_range(&mut self, range_utf16: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        self.restart_caret(cx);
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
        self.restart_caret(cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Tab moves between fields or does nothing; a press an agent sends would type it.
        if new_text == "\t" {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // Typing, and what an input method commits, undo in runs; a paste is a step of its own (`paste`).
        if !self.pasting {
            self.record(EditKind::Typing);
        }
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed { deleted: new_text.is_empty() && !range.is_empty() });
        self.restart_caret(cx);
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
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.record(EditKind::Typing);
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.marked_range = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed { deleted: new_text.is_empty() && !range.is_empty() });
        self.restart_caret(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let last_layout = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let (start, end) = (self.shown_offset(range.start), self.shown_offset(range.end));
        if end > placed_prefix(&self.shown_text(), &last_layout.text) {
            return None;
        }
        let x = |index| {
            (bounds.left() + last_layout.x_for_index(index) - self.scroll_x).max(bounds.left()).min(bounds.right())
        };
        Some(Bounds::from_corners(point(x(start), bounds.top()), point(x(end), bounds.bottom())))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx).into_iter().collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.shown_text() {
            return None;
        }
        Some(self.offset_to_utf16(self.content_offset(last_layout.closest_index_for_x(line_point.x + self.scroll_x))))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

/// How far into `text` the line on screen places its characters: the part they share, as the line lags behind what was
/// typed until the next frame, and an empty field's line is its placeholder. The text's start always has a place, where
/// an input method shows its first candidates.
fn placed_prefix(text: &str, line: &str) -> usize {
    text.char_indices()
        .zip(line.chars())
        .find(|((_, a), b)| a != b)
        .map_or(text.len().min(line.len()), |((at, _), _)| at)
}

/// Move just enough to reveal the caret. Growing the field or shortening the text also unwinds any excess scroll.
fn line_scroll_x(previous: Pixels, width: Pixels, line: Pixels, caret: Pixels) -> Pixels {
    let visible = (width - px(2.)).max(px(0.));
    previous.max(caret - visible).min(caret).min(line - visible).max(px(0.))
}

struct PrepaintState {
    line: Option<ShapedLine>,
    scroll_x: Pixels,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.shown_text();
        let selected_range =
            input.shown_offset(input.selected_range.start)..input.shown_offset(input.selected_range.end);
        let cursor = input.shown_offset(input.cursor_offset());
        let style = window.text_style();
        let content_empty = content.is_empty();
        let (display_text, text_color) = if content.is_empty() {
            (input.placeholder.clone(), input.placeholder_color)
        } else {
            (content, input.text_color)
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = input.marked_range.as_ref().filter(|_| !input.secure) {
            vec![
                TextRun { len: marked_range.start, ..run.clone() },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle { color: Some(run.color), thickness: px(1.0), wavy: false }),
                    ..run.clone()
                },
                TextRun { len: display_text.len() - marked_range.end, ..run },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let editing = input.focus_handle.is_focused(window);
        if input.truncates && !editing && !content_empty && input.marked_range.is_none() {
            let mut wrapper = window.text_system().line_wrapper(style.font(), font_size);
            let (text, runs) =
                wrapper.truncate_line(display_text, bounds.size.width, "…", &runs, gpui::TruncateFrom::End);
            let line = window.text_system().shape_line(text, font_size, &runs, None);
            return PrepaintState { line: Some(line), scroll_x: px(0.), cursor: None, selection: None };
        }
        let line = window.text_system().shape_line(display_text, font_size, &runs, None);
        let cursor_x = line.x_for_index(cursor);
        let scroll_x = line_scroll_x(input.scroll_x, bounds.size.width, line.width(), cursor_x);
        let left = bounds.left() - scroll_x;
        let (selection, cursor) = if selected_range.is_empty() {
            let cursor = fill(
                Bounds::new(point(left + cursor_x, bounds.top()), size(px(1.), bounds.size.height)),
                input.cursor_color,
            );
            (None, Some(cursor))
        } else {
            // A field in a window in the background shows its selection grey, as AppKit's unemphasized one: an
            // opaque grey (70 of 255 in the dark).
            let color = if window.is_window_active() {
                input.selection_color
            } else if matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark)
            {
                gpui::rgb(0x464646).into()
            } else {
                gpui::rgb(0xdcdcdc).into()
            };
            let selection = fill(
                Bounds::from_corners(
                    point(left + line.x_for_index(selected_range.start), bounds.top()),
                    point(left + line.x_for_index(selected_range.end), bounds.bottom()),
                ),
                color,
            );
            (Some(selection), None)
        };
        PrepaintState { line: Some(line), scroll_x, cursor, selection }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);
        let Some(line) = prepaint.line.take() else {
            return;
        };
        let active = prepaint.cursor.is_some() && focus_handle.is_focused(window) && window.is_window_active();
        let show_caret = self.input.update(cx, |input, cx| {
            input.scroll_x = prepaint.scroll_x;
            input.last_bounds = Some(bounds);
            input.paint_caret(active, cx)
        });
        // Clipped only at its sides, as one line of text is (ThirdParty/gpui/patches/0075): the tails of letters may
        // reach past the line's box.
        let mut sides = bounds;
        sides.origin.y -= bounds.size.height;
        sides.size.height *= 3.;
        window.with_content_mask(Some(gpui::ContentMask { bounds: sides }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection)
            }
            let origin = point(bounds.left() - prepaint.scroll_x, bounds.top());
            line.paint(origin, window.line_height(), gpui::TextAlign::Left, None, window, cx).ok();
            // A window in the background shows no caret, as AppKit's fields do.
            if show_caret && let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        self.input.update(cx, |input, _| {
            input.last_layout = Some(line);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .flex()
            .w_full()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .map(|root| Self::text_service_actions(root, cx))
            .map(|root| Self::editing_actions(root, cx))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::confirm))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() });
        let Some((id, label)) = self.named.clone() else { return root.into_any_element() };
        let label = if label.is_empty() { self.placeholder.clone() } else { label };
        root.id(id.clone())
            .role(gpui::Role::TextInput)
            .accessibility_id(id)
            .aria_label(label)
            .when(!self.secure, |root| root.aria_value(self.content.clone()))
            .into_any_element()
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The text fields' key bindings; `primary` is "cmd" on macOS and "ctrl" elsewhere. On the Mac they are AppKit's
/// standard key bindings for a field editor (`StandardKeyBinding.dict`); elsewhere the edit controls' keys. A key
/// that is a menu item's shortcut in the Mac app (Control-D, Developer Mode) stays the menu's, as there.
pub fn key_bindings(primary: &str) -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    let context = Some(KEY_CONTEXT);
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("up", MoveUp, context),
        KeyBinding::new("down", MoveDown, context),
        KeyBinding::new(crate::ui::keys(format!("{primary}-a")), SelectAll, context),
        KeyBinding::new(crate::ui::keys(format!("{primary}-v")), Paste, context),
        KeyBinding::new(crate::ui::keys(format!("{primary}-c")), Copy, context),
        KeyBinding::new(crate::ui::keys(format!("{primary}-x")), Cut, context),
        KeyBinding::new("enter", Confirm, context),
    ];
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("ctrl-h", Backspace, context),
            KeyBinding::new("ctrl-backspace", DeleteBackwardDecomposing, context),
            KeyBinding::new("alt-backspace", DeleteWordBackward, context),
            KeyBinding::new("ctrl-alt-backspace", DeleteWordBackward, context),
            KeyBinding::new("cmd-backspace", DeleteToLineStart, context),
            KeyBinding::new("alt-delete", DeleteWordForward, context),
            KeyBinding::new("ctrl-d", Delete, context),
            KeyBinding::new("ctrl-k", KillToEnd, context),
            KeyBinding::new("ctrl-y", Yank, context),
            KeyBinding::new("ctrl-t", Transpose, context),
            KeyBinding::new("ctrl-o", OpenLine, context),
            KeyBinding::new("ctrl-b", Left, context),
            KeyBinding::new("ctrl-f", Right, context),
            KeyBinding::new("ctrl-shift-b", SelectLeft, context),
            KeyBinding::new("ctrl-shift-f", SelectRight, context),
            KeyBinding::new("alt-left", WordLeft, context),
            KeyBinding::new("alt-right", WordRight, context),
            KeyBinding::new("ctrl-alt-b", WordLeft, context),
            KeyBinding::new("ctrl-alt-f", WordRight, context),
            KeyBinding::new("alt-shift-left", SelectWordLeft, context),
            KeyBinding::new("alt-shift-right", SelectWordRight, context),
            KeyBinding::new("ctrl-alt-shift-b", SelectWordLeft, context),
            KeyBinding::new("ctrl-alt-shift-f", SelectWordRight, context),
            KeyBinding::new("cmd-left", Home, context),
            KeyBinding::new("cmd-right", End, context),
            KeyBinding::new("ctrl-a", Home, context),
            KeyBinding::new("ctrl-e", End, context),
            KeyBinding::new("ctrl-left", Home, context),
            KeyBinding::new("ctrl-right", End, context),
            KeyBinding::new("cmd-shift-left", SelectLineStart, context),
            KeyBinding::new("cmd-shift-right", SelectLineEnd, context),
            KeyBinding::new("ctrl-shift-a", SelectLineStart, context),
            KeyBinding::new("ctrl-shift-e", SelectLineEnd, context),
            KeyBinding::new("ctrl-shift-left", SelectLineStart, context),
            KeyBinding::new("ctrl-shift-right", SelectLineEnd, context),
            KeyBinding::new("ctrl-p", MoveUp, context),
            KeyBinding::new("ctrl-n", MoveDown, context),
            KeyBinding::new("alt-up", Home, context),
            KeyBinding::new("alt-down", End, context),
            KeyBinding::new("shift-up", SelectUp, context),
            KeyBinding::new("shift-down", SelectDown, context),
            KeyBinding::new("ctrl-shift-p", SelectUp, context),
            KeyBinding::new("ctrl-shift-n", SelectDown, context),
            KeyBinding::new("alt-shift-up", SelectUp, context),
            KeyBinding::new("alt-shift-down", SelectDown, context),
            KeyBinding::new("cmd-up", DocumentStart, context),
            KeyBinding::new("cmd-down", DocumentEnd, context),
            KeyBinding::new("cmd-shift-up", SelectDocumentStart, context),
            KeyBinding::new("cmd-shift-down", SelectDocumentEnd, context),
            // Home and End only scroll a field in AppKit, which leaves the caret; with Shift they select to the
            // text's ends, as Page Up and Page Down do.
            KeyBinding::new("shift-home", SelectDocumentStart, context),
            KeyBinding::new("shift-end", SelectDocumentEnd, context),
            KeyBinding::new("shift-pageup", SelectDocumentStart, context),
            KeyBinding::new("shift-pagedown", SelectDocumentEnd, context),
        ]);
    } else {
        bindings.extend([
            KeyBinding::new("ctrl-backspace", DeleteWordBackward, context),
            KeyBinding::new("ctrl-delete", DeleteWordForward, context),
            KeyBinding::new("ctrl-left", WordLeft, context),
            KeyBinding::new("ctrl-right", WordRight, context),
            KeyBinding::new("ctrl-shift-left", SelectWordLeft, context),
            KeyBinding::new("ctrl-shift-right", SelectWordRight, context),
            KeyBinding::new("home", Home, context),
            KeyBinding::new("end", End, context),
            KeyBinding::new("shift-home", SelectLineStart, context),
            KeyBinding::new("shift-end", SelectLineEnd, context),
            KeyBinding::new("ctrl-home", DocumentStart, context),
            KeyBinding::new("ctrl-end", DocumentEnd, context),
            KeyBinding::new("ctrl-shift-home", SelectDocumentStart, context),
            KeyBinding::new("ctrl-shift-end", SelectDocumentEnd, context),
            KeyBinding::new("ctrl-y", crate::ui::text_services::Redo, context),
            KeyBinding::new("shift-delete", Cut, context),
            KeyBinding::new("ctrl-insert", Copy, context),
            KeyBinding::new("shift-insert", Paste, context),
        ]);
    }
    bindings
}

#[test]
fn inline_completion_keeps_the_typed_edge_visible_until_accepted() {
    let prefix = "café";
    let suffix = format!(".example/{}", "section/".repeat(40));
    let mut edit = TextEdit::completion(format!("{prefix}{suffix}"), prefix.len());
    assert_eq!(&edit.text[edit.selection.clone()], suffix);
    let scroll = |offset: usize| line_scroll_x(px(0.), px(280.), px(1800.), px(offset as f32 * 6.));
    assert_eq!(edit.cursor(), prefix.len());
    assert_eq!(scroll(edit.cursor()), px(0.));
    edit.apply_motion(Motion::Right, WordEnd::PLATFORM);
    assert_eq!(edit.cursor(), edit.text.len());
    assert!(edit.selection.is_empty());
    assert!(scroll(edit.cursor()) > px(0.));
}

#[test]
fn one_line_fields_keep_the_caret_visible_when_narrowed_or_edited() {
    let scroll = |previous, width, line, caret| line_scroll_x(px(previous), px(width), px(line), px(caret));
    // A long address in a horizontal pair of pages. Leave room for the caret and a point of padding.
    assert_eq!(scroll(0., 426., 507., 507.), px(83.));
    assert_eq!(scroll(83., 426., 507., 430.), px(83.));
    assert_eq!(scroll(83., 426., 507., 21.), px(21.));
    assert_eq!(scroll(83., 426., 507., 0.), px(0.));
    assert_eq!(scroll(83., 426., 480., 480.), px(56.));
    assert_eq!(scroll(83., 630., 507., 507.), px(0.));
    assert_eq!(scroll(83., 426., 0., 0.), px(0.));
    assert_eq!(scroll(0., 0., 507., 6.), px(6.));
}

#[test]
fn an_input_method_finds_the_caret_before_the_line_shows_the_text() {
    // An empty field shows its placeholder.
    assert_eq!(placed_prefix("", "Search or Enter URL…"), 0);
    // The composition's first letter, and one more after "东京": its start keeps its place.
    assert_eq!(placed_prefix("n", "Search or Enter URL…"), 0);
    assert_eq!(placed_prefix("东京ni", "东京n"), "东京n".len());
    assert_eq!(placed_prefix("东京你", "东京ni"), "东京".len());
    assert_eq!(placed_prefix("ni'hao", "ni'hao"), 6);
    assert_eq!(placed_prefix("ni", "ni'hao"), 2);
}

#[test]
fn secure_ime_queries_mask_composition_and_selection_without_moving_utf16_offsets() {
    let input = "a🔑e\u{301}東京";
    for selection in [input, &input[1..5], &input[5..8], &input[8..], ""] {
        let surrounding = ime_text(selection, true);
        assert!(surrounding.chars().all(|ch| ch == BULLET));
        assert_eq!(surrounding.encode_utf16().count(), selection.encode_utf16().count());
        assert_eq!(ime_text(selection, false), selection);
    }
    assert_eq!(ime_text(&input[1..5], true), "••");
}

#[test]
fn secure_kills_delete_the_selection_or_suffix_without_sharing_it_with_yank() {
    let sample = "🔑synthetic-test-data";
    let mut suffix = TextEdit::new(&format!("a{sample}"), 1..1);
    assert!(kill_to_end(&mut suffix, true));
    assert_eq!(suffix.text, "a");
    let mut selection = TextEdit::new(&format!("a{sample}b"), 1..1 + sample.len());
    selection.reversed = true;
    assert!(kill_to_end(&mut selection, true));
    assert_eq!(selection.text, "ab");
    assert_eq!(selection.selection, 1..1);
    let mut other = TextEdit::new("", 0..0);
    other.yank();
    assert_ne!(other.text, sample);
}

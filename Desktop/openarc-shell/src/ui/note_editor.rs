//! A note over its tab's page, as the AppKit interface's `BrowserNoteEditorView`: a title and the rich text under
//! it in a centered column 680 pt at most, the format bar over selected text, the note's menu, and the Markdown
//! shortcuts. Edits save on their own a moment after typing stops. The text is the shell's own
//! ([`crate::notes::document`]); this lays it out with GPUI's text system and takes the keyboard, the pointer and
//! the platform's input methods.

use std::{collections::HashMap, ops::Range, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler, EventEmitter,
    ExternalPaths, FocusHandle, Focusable, Font, FontStyle, FontWeight, Hsla, KeyBinding, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, RenderImage, Role, ScrollHandle, ShapedLine, StrikethroughStyle, Task, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, canvas, div, fill, point, prelude::*, px, size,
};
use openarc_core::notes::markdown::CoreNoteBlock;
use unicode_segmentation::UnicodeSegmentation as _;

use crate::ui::settings::ts;
use crate::{
    notes::{
        document::{self, Document, IMAGE_CHARACTER, Mark, Marks, byte_to_utf16, utf16_to_byte},
        untitled,
    },
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        symbols::Weight,
        text_input,
        theme::{self, Theme},
    },
};

mod context_menu;
mod inline;
mod text_services;
mod writing_tools;

actions!(
    note_editor,
    [
        Backspace,
        Delete,
        DeleteWordBackward,
        DeleteToLineStart,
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
        DocumentStart,
        DocumentEnd,
        SelectDocumentStart,
        SelectDocumentEnd,
        Newline,
        Indent,
        Outdent,
        Undo,
        Redo,
        Bold,
        Italic,
        Underline,
        Strikethrough,
        EditLink,
        TextBlock,
        Heading1,
        Heading2,
        Heading3,
        NumberedList,
        BulletedList,
        PasteAsPlainText,
    ]
);

const KEY_CONTEXT: &str = "NoteEditor";

/// `BrowserNoteEditorLayout` and `BrowserNoteTextStyle`.
const COLUMN_WIDTH: Pixels = px(680.);
const MINIMUM_SIDE_INSET: Pixels = px(40.);
const TOP_INSET: Pixels = px(56.);
const TITLE_GAP: Pixels = px(14.);
const TITLE_SIZE: Pixels = px(30.);
const BODY_SIZE: Pixels = px(15.);
const LINE_HEIGHT_MULTIPLE: f32 = 1.25;
const LIST_INDENT: Pixels = px(24.);
const MARKER_GAP: Pixels = px(7.);
const MAXIMUM_IMAGE_WIDTH: Pixels = px(640.);
const FORMAT_BAR_HEIGHT: Pixels = px(32.);
const FORMAT_BUTTON_WIDTH: Pixels = px(30.);
/// A text field draws its text this far inside its frame.
const TITLE_TEXT_INSET: Pixels = px(2.);
/// Edits save this long after typing stops.
const SAVE_DELAY: Duration = Duration::from_millis(600);

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    let context = Some(KEY_CONTEXT);
    let key = |keys: String| crate::ui::keys(keys);
    let p = primary;
    let word = if cfg!(target_os = "macos") { "alt" } else { "ctrl" };
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new(key(format!("{word}-backspace")), DeleteWordBackward, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new(key(format!("{word}-left")), WordLeft, context),
        KeyBinding::new(key(format!("{word}-right")), WordRight, context),
        KeyBinding::new(key(format!("{word}-shift-left")), SelectWordLeft, context),
        KeyBinding::new(key(format!("{word}-shift-right")), SelectWordRight, context),
        KeyBinding::new("home", LineStart, context),
        KeyBinding::new("end", LineEnd, context),
        KeyBinding::new("shift-home", SelectLineStart, context),
        KeyBinding::new("shift-end", SelectLineEnd, context),
        KeyBinding::new("enter", Newline, context),
        KeyBinding::new("shift-enter", Newline, context),
        KeyBinding::new("tab", Indent, context),
        KeyBinding::new("shift-tab", Outdent, context),
        KeyBinding::new(key(format!("{p}-a")), text_input::SelectAll, context),
        KeyBinding::new(key(format!("{p}-c")), text_input::Copy, context),
        KeyBinding::new(key(format!("{p}-x")), text_input::Cut, context),
        KeyBinding::new(key(format!("{p}-v")), text_input::Paste, context),
        KeyBinding::new(key(format!("{p}-alt-shift-v")), PasteAsPlainText, context),
        KeyBinding::new(key(format!("{p}-z")), Undo, context),
        KeyBinding::new(key(format!("{p}-shift-z")), Redo, context),
        KeyBinding::new(key(format!("{p}-b")), Bold, context),
        KeyBinding::new(key(format!("{p}-i")), Italic, context),
        KeyBinding::new(key(format!("{p}-u")), Underline, context),
        KeyBinding::new(key(format!("{p}-shift-x")), Strikethrough, context),
        KeyBinding::new(key(format!("{p}-k")), EditLink, context),
        KeyBinding::new(key(format!("{p}-alt-0")), TextBlock, context),
        KeyBinding::new(key(format!("{p}-alt-1")), Heading1, context),
        KeyBinding::new(key(format!("{p}-alt-2")), Heading2, context),
        KeyBinding::new(key(format!("{p}-alt-3")), Heading3, context),
        KeyBinding::new(key(format!("{p}-shift-7")), NumberedList, context),
        KeyBinding::new(key(format!("{p}-shift-8")), BulletedList, context),
    ];
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-left", LineStart, context),
            KeyBinding::new("cmd-right", LineEnd, context),
            KeyBinding::new("cmd-shift-left", SelectLineStart, context),
            KeyBinding::new("cmd-shift-right", SelectLineEnd, context),
            KeyBinding::new("cmd-up", DocumentStart, context),
            KeyBinding::new("cmd-down", DocumentEnd, context),
            KeyBinding::new("cmd-shift-up", SelectDocumentStart, context),
            KeyBinding::new("cmd-shift-down", SelectDocumentEnd, context),
            KeyBinding::new("cmd-backspace", DeleteToLineStart, context),
            KeyBinding::new("ctrl-a", LineStart, context),
            KeyBinding::new("ctrl-e", LineEnd, context),
        ]);
    } else {
        bindings.extend([
            KeyBinding::new("ctrl-home", DocumentStart, context),
            KeyBinding::new("ctrl-end", DocumentEnd, context),
            KeyBinding::new("ctrl-shift-home", SelectDocumentStart, context),
            KeyBinding::new("ctrl-shift-end", SelectDocumentEnd, context),
        ]);
    }
    bindings
}

/// What the editor asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum NoteEditorEvent {
    /// The title changed: it saves at once, and the tab takes it.
    TitleChanged(String),
    /// The text saved: its Markdown and the new pictures it shows.
    BodyChanged { markdown: String, images: HashMap<String, Vec<u8>> },
    /// A link clicked opens in a new tab.
    OpenLink(String),
    /// Delete Note… confirmed.
    Delete,
}

/// The editor's two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    Body,
}

/// A field's text and where the caret and selection are.
#[derive(Clone)]
struct Area {
    document: Document,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    /// Marks turned on or off with nothing selected, for what is typed next.
    typing: Option<Marks>,
    /// Up and Down keep to the column they started in.
    goal_x: Option<Pixels>,
}

impl Area {
    fn new(document: Document) -> Self {
        Self { document, selection: 0..0, reversed: false, marked: None, typing: None, goal_x: None }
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
        self.typing = None;
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.document
            .text()
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let text = self.document.text();
        text.grapheme_indices(true).find_map(|(index, _)| (index > offset).then_some(index)).unwrap_or(text.len())
    }

    fn previous_word(&self, offset: usize) -> usize {
        let text = self.document.text();
        let mut found = 0;
        for (index, word) in text.split_word_bound_indices() {
            if index >= offset {
                break;
            }
            if word.chars().any(char::is_alphanumeric) {
                found = index;
            }
        }
        found
    }

    fn next_word(&self, offset: usize) -> usize {
        let text = self.document.text();
        for (index, word) in text.split_word_bound_indices() {
            let end = index + word.len();
            if end > offset && word.chars().any(char::is_alphanumeric) {
                return end;
            }
        }
        text.len()
    }
}

/// One paragraph as laid out, from the top of the editor's content.
struct ParagraphLayout {
    range: Range<usize>,
    top: Pixels,
    height: Pixels,
    x: Pixels,
    line_height: Pixels,
    /// How far the glyphs sit below where GPUI would center them in a line.
    shift: Pixels,
    /// The spacing after it, which its last line's selection takes in, as a line fragment does.
    after: Pixels,
    ascent: Pixels,
    descent: Pixels,
    line: WrappedLine,
    marker: Option<ShapedLine>,
    image: Option<(Arc<RenderImage>, gpui::Size<Pixels>)>,
    /// The lines of a paragraph with pictures beside its text, which the editor breaks itself; `line` is then unused.
    inline: Option<Vec<inline::InlineLine>>,
}

struct AreaLayout {
    paragraphs: Vec<ParagraphLayout>,
    placeholder: Option<WrappedLine>,
    /// The right edge of the column.
    right: Pixels,
}

/// The whole editor as laid out for one width.
struct NoteLayout {
    title: AreaLayout,
    body: AreaLayout,
    title_bounds: Bounds<Pixels>,
    body_bounds: Bounds<Pixels>,
    height: Pixels,
}

impl NoteLayout {
    fn area(&self, field: Field) -> &AreaLayout {
        match field {
            Field::Title => &self.title,
            Field::Body => &self.body,
        }
    }
}

/// Font, colors and spacing of one block.
struct BlockStyle {
    size: Pixels,
    weight: FontWeight,
    before: Pixels,
    after: Pixels,
    indent: Pixels,
}

fn block_style(block: CoreNoteBlock) -> BlockStyle {
    let base =
        BlockStyle { size: BODY_SIZE, weight: FontWeight::NORMAL, before: px(0.), after: px(6.), indent: px(0.) };
    match block {
        CoreNoteBlock::Heading { level: 1 } => {
            BlockStyle { size: px(26.), weight: FontWeight::BOLD, before: px(14.), after: px(4.), ..base }
        }
        CoreNoteBlock::Heading { level: 2 } => {
            BlockStyle { size: px(21.), weight: FontWeight::BOLD, before: px(10.), after: px(4.), ..base }
        }
        CoreNoteBlock::Heading { .. } => {
            BlockStyle { size: px(17.), weight: FontWeight::SEMIBOLD, before: px(10.), after: px(4.), ..base }
        }
        CoreNoteBlock::Bulleted { level } | CoreNoteBlock::Numbered { level } => {
            BlockStyle { after: px(2.), indent: LIST_INDENT * (level + 1) as f32, ..base }
        }
        CoreNoteBlock::Paragraph => base,
    }
}

/// The note's text colors: the system's text, placeholder, secondary and link colors.
#[derive(Clone, Copy)]
struct Colors {
    text: Hsla,
    placeholder: Hsla,
    secondary: Hsla,
    link: Hsla,
    selection: Hsla,
    inactive_selection: Hsla,
    caret: Hsla,
}

impl Colors {
    fn for_theme(theme: &Theme) -> Self {
        if theme.dark {
            Self {
                text: gpui::white(),
                placeholder: gpui::hsla(0., 0., 1., 0.55),
                secondary: gpui::hsla(0., 0., 1., 0.55),
                link: gpui::rgb(0x419cff).into(),
                selection: gpui::rgba(0x3f638bff).into(),
                inactive_selection: gpui::rgb(0x464646).into(),
                caret: gpui::white(),
            }
        } else {
            Self {
                text: gpui::black(),
                placeholder: gpui::hsla(0., 0., 0., 0.25),
                secondary: gpui::hsla(0., 0., 0., 0.5),
                link: gpui::rgb(0x0068da).into(),
                selection: gpui::rgba(0xb3d7ffff).into(),
                inactive_selection: gpui::rgb(0xdcdcdc).into(),
                caret: gpui::black(),
            }
        }
    }
}

fn font(weight: FontWeight, italic: bool) -> Font {
    Font {
        weight,
        style: if italic { FontStyle::Italic } else { FontStyle::Normal },
        ..gpui::font(theme::ui_font_family())
    }
}

struct Snapshot {
    title: Area,
    body: Area,
    field: Field,
    /// What the step undoes, as Edit ▸ Undo names it ("Typing", "Paste"); empty for a plain Undo.
    name: &'static str,
}

pub struct NoteEditor {
    pub note_id: String,
    /// The note is gone or kept on another computer: the editor says so instead.
    missing: bool,
    title: Area,
    body: Area,
    title_focus: FocusHandle,
    body_focus: FocusHandle,
    /// The field the keyboard was last in.
    field: Field,
    scroll: ScrollHandle,
    theme: Theme,
    /// The editor's size, which the window sets.
    pub size: gpui::Size<Pixels>,
    layout: Option<Rc<NoteLayout>>,
    /// Where the content's top left was last painted, in the window.
    origin: Point<Pixels>,
    selecting: Option<Field>,
    save_task: Option<Task<()>>,
    unsaved: bool,
    /// Pictures pasted since the last save.
    unsaved_images: HashMap<String, Vec<u8>>,
    images: HashMap<String, Option<Arc<RenderImage>>>,
    image_data: Box<dyn Fn(&str) -> Option<Arc<Vec<u8>>>>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Typing continues the last undo step.
    coalescing: bool,
    /// The caret moved or the text changed: the next layout scrolls the caret into view.
    reveal_caret: bool,
    /// The spelling checker's and the substitutions' switches (Edit ▸ Spelling and Grammar, Substitutions).
    checks: crate::ui::text_services::TextChecks,
    /// The misspellings and grammar the checker marked in the body.
    marked: Vec<text_services::Marked>,
    /// The note's spelling document, for the words ignored in it.
    spell_tag: i64,
    check_task: Option<Task<()>>,
    /// The name the next undo step takes, when it is not typing.
    undo_name: Option<&'static str>,
    /// What Writing Tools reads of the note and the changes it hands back.
    writing_tools: Rc<writing_tools::Host>,
    _writing_tools_task: Task<()>,
}

impl EventEmitter<NoteEditorEvent> for NoteEditor {}

impl NoteEditor {
    /// The editor for a note: its title and Markdown, `None` for a missing note, and how to read its pictures.
    pub fn new(
        note_id: String,
        note: Option<(&str, &str)>,
        image_data: impl Fn(&str) -> Option<Arc<Vec<u8>>> + 'static,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Self {
        let (title, markdown) = note.unwrap_or_default();
        let (edits, received) = async_channel::unbounded();
        let writing_tools_task = cx.spawn(async move |this, cx| {
            while let Ok(edit) = received.recv().await {
                if this.update(cx, |this, cx| this.apply_writing_tools_edit(edit, cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            note_id,
            missing: note.is_none(),
            title: Area::new(Document::plain(title)),
            body: Area::new(Document::from_markdown(markdown)),
            title_focus: cx.focus_handle(),
            body_focus: cx.focus_handle(),
            field: Field::Title,
            scroll: ScrollHandle::new(),
            theme,
            size: gpui::size(px(800.), px(600.)),
            layout: None,
            origin: Point::default(),
            selecting: None,
            save_task: None,
            unsaved: false,
            unsaved_images: HashMap::new(),
            images: HashMap::new(),
            image_data: Box::new(image_data),
            undo: Vec::new(),
            redo: Vec::new(),
            coalescing: false,
            reveal_caret: false,
            checks: text_services::default_checks(),
            marked: Vec::new(),
            spell_tag: openarc_native::commands::spell_document_tag(),
            check_task: None,
            undo_name: None,
            writing_tools: writing_tools::Host::new(edits),
            _writing_tools_task: writing_tools_task,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.document.text().trim().is_empty() && self.body.document.text().trim().is_empty()
    }

    /// Puts the keyboard in the note: the title while the note is empty, else the text.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.missing {
            return;
        }
        let field = if self.is_empty() { Field::Title } else { Field::Body };
        self.focus_field(field, window, cx);
    }

    /// Whether the keyboard is in the note.
    pub fn contains_focus(&self, window: &Window) -> bool {
        self.title_focus.is_focused(window) || self.body_focus.is_focused(window)
    }

    fn focus_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.field = field;
        let handle = match field {
            Field::Title => self.title_focus.clone(),
            Field::Body => self.body_focus.clone(),
        };
        window.focus(&handle, cx);
        cx.notify();
    }

    /// The note changed elsewhere, as another window's editor: shows it unless this one has unsaved text.
    pub fn reload(&mut self, title: &str, markdown: &str, window: &Window, cx: &mut Context<Self>) {
        if !self.title_focus.is_focused(window) && self.title.document.text() != title {
            self.title = Area::new(Document::plain(title));
        }
        if !self.unsaved && self.body.document.to_markdown() != markdown {
            let caret = self.body.caret();
            self.body = Area::new(Document::from_markdown(markdown));
            let caret = caret.min(self.body.document.len());
            self.body.select(caret, caret);
        }
        cx.notify();
    }

    /// Saves now what the timer would save shortly.
    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        if let Some((markdown, images)) = self.take_unsaved() {
            cx.emit(NoteEditorEvent::BodyChanged { markdown, images });
        }
    }

    /// The text not saved yet, as its Markdown and the new pictures it shows, for the window to save at once (the
    /// editor goes, or the app quits).
    pub fn take_unsaved(&mut self) -> Option<(String, HashMap<String, Vec<u8>>)> {
        self.save_task = None;
        if !self.unsaved || self.missing {
            return None;
        }
        self.unsaved = false;
        let markdown = self.body.document.to_markdown();
        let shown = self.body.document.image_ids();
        let images: HashMap<String, Vec<u8>> = self
            .unsaved_images
            .iter()
            .filter(|(id, _)| shown.contains(id))
            .map(|(id, data)| (id.clone(), data.clone()))
            .collect();
        self.unsaved_images.retain(|id, _| !shown.contains(id));
        Some((markdown, images))
    }

    /// The note as Markdown, its title first, as Copy as Markdown and Export give it.
    pub fn markdown_document(&self) -> String {
        let title = openarc_core::notes::display_title(self.title.document.text(), untitled());
        openarc_core::notes::export_document(&title, &self.body.document.to_markdown())
    }

    fn area(&self, field: Field) -> &Area {
        match field {
            Field::Title => &self.title,
            Field::Body => &self.body,
        }
    }

    fn area_mut(&mut self, field: Field) -> &mut Area {
        match field {
            Field::Title => &mut self.title,
            Field::Body => &mut self.body,
        }
    }

    /// The field the keyboard is in, or was last in.
    fn focused(&self, window: &Window) -> Field {
        if self.title_focus.is_focused(window) {
            Field::Title
        } else if self.body_focus.is_focused(window) {
            Field::Body
        } else {
            self.field
        }
    }

    // MARK: Editing

    fn snapshot(&mut self, coalesce: bool) {
        let name = self.undo_name.take().unwrap_or_else(|| ts("browser.easel.undo.typing"));
        if coalesce && self.coalescing {
            return;
        }
        self.undo.push(Snapshot { title: self.title.clone(), body: self.body.clone(), field: self.field, name });
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.coalescing = coalesce;
    }

    fn changed(&mut self, field: Field, cx: &mut Context<Self>) {
        self.reveal_caret = true;
        match field {
            Field::Title => cx.emit(NoteEditorEvent::TitleChanged(self.title.document.text().to_owned())),
            Field::Body => {
                self.schedule_check(cx);
                self.unsaved = true;
                self.save_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SAVE_DELAY).await;
                    this.update(cx, |this, cx| this.save_now(cx)).ok();
                }));
            }
        }
        cx.notify();
    }

    /// Typed or pasted text in place of the selection, with the Markdown shortcuts a typed character finishes.
    fn insert(&mut self, field: Field, range: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        let typed_one = text.chars().count() == 1 && range.as_ref().is_none_or(|range| range.is_empty());
        self.snapshot(typed_one && text != " " && text != "\n");
        let area = self.area_mut(field);
        let range = range.or(area.marked.take()).unwrap_or(area.selection.clone());
        let marks = area.typing.take().unwrap_or_else(|| area.document.typing_marks(range.start));
        let text = if field == Field::Title { text.replace('\n', " ") } else { text.to_owned() };
        area.document.replace(range.clone(), &text, &marks);
        let caret = range.start + text.len();
        area.select(caret, caret);
        area.marked = None;
        area.goal_x = None;
        if field == Field::Body && typed_one && range.is_empty() {
            let applied = if text == " " && self.body.document.block_shortcut_target(caret).is_some() {
                self.body.document.apply_block_shortcut(caret)
            } else {
                None
            }
            .or_else(|| {
                ["*", "_", "~", " "]
                    .contains(&text.as_str())
                    .then(|| self.body.document.apply_inline_shortcut(caret))
                    .flatten()
            });
            if let Some(caret) = applied {
                self.body.select(caret, caret);
                // Text typed after a shortcut is plain again.
                self.body.typing = Some(Marks::default());
            }
            if applied.is_none() {
                self.after_typing(&text, caret);
            }
            // An address typed before a space or a line break becomes a link.
            let caret = self.body.caret();
            if applied.is_none() && (text == " " || text == "\n") && self.links_typed_addresses() {
                self.body.document.link_typed_address(caret - 1);
            }
        }
        self.changed(field, cx);
    }

    fn replace_selection(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        self.insert(field, None, text, cx);
    }

    fn delete_range(&mut self, field: Field, range: Range<usize>, cx: &mut Context<Self>) {
        if range.is_empty() {
            return;
        }
        self.snapshot(false);
        let area = self.area_mut(field);
        let marks = area.document.typing_marks(range.start);
        area.document.replace(range.clone(), "", &marks);
        area.select(range.start, range.start);
        self.changed(field, cx);
    }

    /// Changes the body's blocks or marks as one undoable step, keeping the selection.
    fn edit_body(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Document, &Range<usize>)) {
        self.undo_name.get_or_insert("");
        self.snapshot(false);
        let selection = self.body.selection.clone();
        change(&mut self.body.document, &selection);
        self.changed(Field::Body, cx);
    }

    fn toggle(&mut self, mark: Mark, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused(window) != Field::Body {
            return;
        }
        if self.body.selection.is_empty() {
            let caret = self.body.caret();
            let mut typing = self.body.typing.clone().unwrap_or_else(|| self.body.document.typing_marks(caret));
            typing.set(mark, !typing.has(mark));
            self.body.typing = Some(typing);
            cx.notify();
            return;
        }
        self.edit_body(cx, |document, range| document.toggle_mark(mark, range));
    }

    fn set_block(&mut self, block: CoreNoteBlock, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused(window) != Field::Body {
            return;
        }
        self.edit_body(cx, |document, range| document.set_block(block, range));
    }

    /// Return: in a heading's end, a plain paragraph after it; in an empty item, a step out of the list.
    fn newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        if field == Field::Title {
            self.body.select(0, 0);
            self.focus_field(Field::Body, window, cx);
            return;
        }
        let selection = self.body.selection.clone();
        let paragraph = self.body.document.paragraph_at(selection.start);
        let block = self.body.document.block(paragraph);
        let content = self.body.document.paragraph_range(paragraph);
        if document::is_list(block) && content.is_empty() && selection.is_empty() {
            self.step_out_of_list(paragraph, block, cx);
            return;
        }
        let at_heading_end =
            matches!(block, CoreNoteBlock::Heading { .. }) && selection.is_empty() && selection.start == content.end;
        self.replace_selection(Field::Body, "\n", cx);
        if at_heading_end {
            self.body.document.set_block_of(paragraph + 1, CoreNoteBlock::Paragraph);
            self.body.typing = Some(Marks::default());
        }
    }

    /// One level out of a list, and out of the list from its first level.
    fn step_out_of_list(&mut self, paragraph: usize, block: CoreNoteBlock, cx: &mut Context<Self>) {
        self.snapshot(false);
        let level = block.list_level() as i64;
        let target = if level > 0 { document::with_list_level(block, level - 1) } else { CoreNoteBlock::Paragraph };
        self.body.document.set_block_of(paragraph, target);
        self.changed(Field::Body, cx);
    }

    fn backspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let area = self.area(field);
        if !area.selection.is_empty() {
            self.delete_range(field, area.selection.clone(), cx);
            return;
        }
        let caret = area.caret();
        if field == Field::Body {
            // Backspace at the start of an item or heading turns it into text first.
            let paragraph = self.body.document.paragraph_at(caret);
            let block = self.body.document.block(paragraph);
            if caret == self.body.document.paragraph_range(paragraph).start && block != CoreNoteBlock::Paragraph {
                if document::is_list(block) {
                    self.step_out_of_list(paragraph, block, cx);
                } else {
                    self.snapshot(false);
                    self.body.document.set_block_of(paragraph, CoreNoteBlock::Paragraph);
                    self.changed(Field::Body, cx);
                }
                return;
            }
        }
        let previous = area.previous_boundary(caret);
        self.delete_range(field, previous..caret, cx);
    }

    fn delete_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let area = self.area(field);
        let range = if area.selection.is_empty() {
            area.caret()..area.next_boundary(area.caret())
        } else {
            area.selection.clone()
        };
        self.delete_range(field, range, cx);
    }

    fn indent(&mut self, offset: i64, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        if field == Field::Title {
            if offset > 0 {
                self.body.select(0, 0);
                self.focus_field(Field::Body, window, cx);
            }
            return;
        }
        let range = self.body.selection.clone();
        let mut probe = self.body.document.clone();
        if probe.indent_list(&range, offset) {
            self.edit_body(cx, |document, range| {
                document.indent_list(range, offset);
            });
        } else if offset > 0 {
            self.replace_selection(Field::Body, "\t", cx);
        }
    }

    // MARK: Moving

    fn move_to(&mut self, field: Field, offset: usize, extend: bool, cx: &mut Context<Self>) {
        let area = self.area_mut(field);
        let anchor = if extend { area.anchor() } else { offset };
        area.select(anchor, offset);
        self.coalescing = false;
        self.reveal_caret = true;
        cx.notify();
    }

    fn horizontal(&mut self, forward: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let area = self.area_mut(field);
        area.goal_x = None;
        let target = if !extend && !area.selection.is_empty() {
            if forward { area.selection.end } else { area.selection.start }
        } else if forward {
            area.next_boundary(area.caret())
        } else {
            area.previous_boundary(area.caret())
        };
        self.move_to(field, target, extend, cx);
    }

    fn word(&mut self, forward: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let area = self.area(field);
        let target = if forward { area.next_word(area.caret()) } else { area.previous_word(area.caret()) };
        self.move_to(field, target, extend, cx);
    }

    fn line_edge(&mut self, end: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let caret = self.area(field).caret();
        let target =
            self.visual_line(field, caret).map(|line| if end { line.end } else { line.start }).unwrap_or(caret);
        self.move_to(field, target, extend, cx);
    }

    fn document_edge(&mut self, end: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let target = if end { self.area(field).document.len() } else { 0 };
        self.move_to(field, target, extend, cx);
    }

    /// Up and Down: the same column a line away; past the first line of the text, the title.
    fn vertical(&mut self, down: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let caret = self.area(field).caret();
        let Some(position) = self.caret_position(field, caret) else { return };
        let x = self.area(field).goal_x.unwrap_or(position.0.x);
        let target = if down { position.0.y + position.1 + px(1.) } else { position.0.y - px(1.) };
        // The spacing between paragraphs holds no line: past it, by a line at a time, to the next one.
        let step = if down { position.1 } else { -position.1 };
        let found = (0..4)
            .map(|steps| self.index_at(field, point(x, target + step * steps as f32)))
            .find(|index| index.is_none_or(|index| index != caret))
            .unwrap_or(Some(caret));
        match found {
            Some(index) if index != caret || !extend => {
                self.move_to(field, index, extend, cx);
            }
            _ => {
                if !extend {
                    match (field, down) {
                        (Field::Body, false) => {
                            let end = self.title.document.len();
                            self.title.select(end, end);
                            self.focus_field(Field::Title, window, cx);
                            return;
                        }
                        (Field::Title, true) => {
                            self.focus_field(Field::Body, window, cx);
                            return;
                        }
                        _ => {}
                    }
                }
                let edge = if down { self.area(field).document.len() } else { 0 };
                self.move_to(field, edge, extend, cx);
            }
        }
        self.area_mut(field).goal_x = Some(x);
    }

    // MARK: Clipboard

    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let area = self.area(field);
        if area.selection.is_empty() {
            return;
        }
        let text = area.document.text()[area.selection.clone()].replace(IMAGE_CHARACTER, "");
        let item = if field == Field::Body {
            ClipboardItem::new_string_with_metadata(text, area.document.markdown_of(area.selection.clone()))
        } else {
            ClipboardItem::new_string(text)
        };
        cx.write_to_clipboard(item);
    }

    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(window, cx);
        let field = self.focused(window);
        let selection = self.smart_delete_range(field);
        self.undo_name = Some(ts("browser.menu.cut"));
        self.delete_range(field, selection, cx);
    }

    /// Paste: Markdown copied from a note keeps its marks; text is read as Markdown; an address over selected text
    /// links it; a picture alone comes in as a picture.
    fn paste(&mut self, plain: bool, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let Some(item) = cx.read_from_clipboard() else { return };
        let text = item.text();
        if field == Field::Title || plain {
            if let Some(text) = text {
                self.undo_name = Some(ts("browser.menu.paste"));
                let text = self.smart_paste_text(field, &text);
                self.replace_selection(field, &text, cx);
            }
            return;
        }
        let selection = self.body.selection.clone();
        // Finder also supplies a string representation of copied files.
        let pictures = super::pictures::clipboard(&item, 16384);
        if !pictures.is_empty() {
            self.insert_pictures(selection, pictures, cx);
            return;
        }
        if let Some(text) = &text {
            let trimmed = text.trim();
            if !selection.is_empty()
                && !trimmed.contains(' ')
                && (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            {
                let link = trimmed.to_owned();
                self.edit_body(cx, |document, range| document.set_link(Some(&link), range));
                return;
            }
        }
        let markdown = item.metadata().cloned().or(text.clone());
        if let Some(markdown) = markdown {
            let pasted = Document::from_markdown(&markdown);
            self.undo_name = Some(ts("browser.menu.paste"));
            self.snapshot(false);
            if pasted.paragraph_count() == 1 {
                // One line keeps the paragraph it lands in.
                let mut single = pasted;
                single.set_block_of(0, self.body.document.block(self.body.document.paragraph_at(selection.start)));
                self.body.document.insert_document(selection.clone(), &single);
                let caret = selection.start + single.len();
                self.body.select(caret, caret);
            } else {
                self.body.document.insert_document(selection.clone(), &pasted);
                let caret = selection.start + pasted.len();
                self.body.select(caret, caret);
            }
            self.changed(Field::Body, cx);
            return;
        }
    }

    /// Pictures pasted or dropped come in where the text is, beside it in its line.
    fn insert_pictures(&mut self, at: Range<usize>, pictures: Vec<Vec<u8>>, cx: &mut Context<Self>) {
        if pictures.is_empty() {
            return;
        }
        self.snapshot(false);
        let plain = Marks::default();
        let document = &mut self.body.document;
        document.replace(at.clone(), "", &plain);
        // Where the caret is, beside the text around it, as a text view inserts an attachment.
        let mut offset = at.start;
        for data in pictures {
            let id = crate::session::new_id();
            let marks = Marks { image: Some(id.clone()), ..Marks::default() };
            document.replace(offset..offset, &IMAGE_CHARACTER.to_string(), &marks);
            offset += IMAGE_CHARACTER.len_utf8();
            self.unsaved_images.insert(id, data);
        }
        self.body.select(offset, offset);
        self.changed(Field::Body, cx);
    }

    /// Picture files dropped on the text come in where they were let go, as a text view takes them: a file the
    /// editor can read as it is, else a PNG of it through the system's image reader.
    fn drop_pictures(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if self.missing {
            return;
        }
        let (field, index) = self.hit(window.mouse_position() - self.origin);
        if field != Field::Body {
            return;
        }
        let pictures: Vec<Vec<u8>> = paths
            .paths()
            .iter()
            .filter_map(|path| {
                let data = std::fs::read(path).ok()?;
                if crate::ui::favicons::decode(&data).is_some() {
                    return Some(data);
                }
                openarc_native::thumbnail_png(&path.to_string_lossy(), 16384)
            })
            .collect();
        if pictures.is_empty() {
            return;
        }
        self.focus_field(Field::Body, window, cx);
        self.insert_pictures(index..index, pictures, cx);
    }

    fn restore(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let title_changed = snapshot.title.document != self.title.document;
        self.title = snapshot.title;
        self.body = snapshot.body;
        self.coalescing = false;
        self.focus_field(snapshot.field, window, cx);
        if title_changed {
            self.changed(Field::Title, cx);
        }
        self.changed(Field::Body, cx);
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.undo.pop() else { return };
        let name = snapshot.name;
        self.redo.push(Snapshot { title: self.title.clone(), body: self.body.clone(), field: self.field, name });
        self.restore(snapshot, window, cx);
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.redo.pop() else { return };
        let name = snapshot.name;
        self.undo.push(Snapshot { title: self.title.clone(), body: self.body.clone(), field: self.field, name });
        self.restore(snapshot, window, cx);
    }

    // MARK: Links, menus

    /// Asks for an address and links the selection to it, as AppKit's sheet does: Add Link, Cancel, and Remove Link
    /// while the selection starts in a link.
    fn edit_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::{LinkAnswer, RemoveButton};
        if self.focused(window) != Field::Body || self.body.selection.is_empty() {
            return;
        }
        let current = self.body.document.link_at(self.body.selection.start).map(str::to_owned);
        let remove = if current.is_some() { RemoveButton::Last } else { RemoveButton::Hidden };
        let current = current.unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let answer = crate::ui::dialogs::link_prompt(
                cx,
                ts("browser.notes.link_prompt"),
                &current,
                "https://",
                ts("browser.notes.link_apply"),
                ts("browser.notes.link_remove"),
                remove,
            )
            .await;
            let link = match answer {
                Some(LinkAnswer::Link(typed)) if typed.is_empty() => return,
                Some(LinkAnswer::Link(typed)) if typed.contains("://") || typed.starts_with("mailto:") => Some(typed),
                Some(LinkAnswer::Link(typed)) => Some(format!("https://{typed}")),
                Some(LinkAnswer::Remove) => None,
                None => return,
            };
            this.update_in(cx, |this, window, cx| {
                this.edit_body(cx, |document, range| document.set_link(link.as_deref(), range));
                this.focus_field(Field::Body, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The format bar's first button: the paragraph's kind.
    fn show_paragraph_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let blocks = [
            (ts("browser.notes.format.text"), CoreNoteBlock::Paragraph),
            (ts("browser.notes.format.heading1"), CoreNoteBlock::Heading { level: 1 }),
            (ts("browser.notes.format.heading2"), CoreNoteBlock::Heading { level: 2 }),
            (ts("browser.notes.format.heading3"), CoreNoteBlock::Heading { level: 3 }),
        ];
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<openarc_native::MenuItem> =
                blocks.iter().map(|(title, _)| openarc_native::MenuItem::new(*title, true)).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| this.set_block(blocks[chosen].1, window, cx)).ok();
        })
        .detach();
    }

    /// The note's menu: Copy as Markdown, Export as Markdown…, Delete Note….
    fn show_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        self.save_now(cx);
        let document = self.markdown_document();
        let title = openarc_core::notes::display_title(self.title.document.text(), untitled());
        cx.spawn_in(window, async move |this, cx| {
            let menu = vec![
                MenuItem::new(ts("browser.notes.copy_markdown"), true),
                MenuItem::new(ts("browser.notes.export_markdown"), true),
                MenuItem::separator(),
                MenuItem::new(ts("browser.notes.delete"), true),
            ];
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            match chosen {
                0 => {
                    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(document))).ok();
                }
                1 => {
                    this.update_in(cx, |this, window, cx| this.export_markdown(&title, window, cx)).ok();
                }
                3 => {
                    let question = openarc_native::Confirmation {
                        title: &crate::ui::settings::tf("browser.notes.delete_confirm_title", &[&title]),
                        message: ts("browser.notes.delete_confirm_message"),
                        confirm: ts("browser.notes.delete_button"),
                        cancel: ts("browser.notes.cancel_button"),
                        suppression: None,
                    };
                    if crate::ui::dialogs::confirm_removal(cx, &question, "trash").await.0 {
                        this.update(cx, |_, cx| cx.emit(NoteEditorEvent::Delete)).ok();
                    }
                }
                _ => {}
            }
        })
        .detach();
    }

    /// Export as Markdown…: the note's file where the person chooses, its pictures in `attachments` beside it.
    fn export_markdown(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!("{}.md", openarc_core::notes::export_file_name(title, untitled()));
        let directory = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join("Downloads");
        // `UTType(filenameExtension: "md")`, a sheet on the note's window on macOS.
        let panel = crate::ui::dialogs::FilePanel { types: &["md"], title: "", message: "" };
        let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &directory);
        let ids = self.body.document.image_ids();
        let images: Vec<(String, Option<Arc<Vec<u8>>>)> = ids
            .iter()
            .map(|id| {
                let data =
                    self.unsaved_images.get(id).map(|data| Arc::new(data.clone())).or_else(|| (self.image_data)(id));
                (id.clone(), data)
            })
            .collect();
        let markdown = self.body.document.to_markdown();
        let title = title.to_owned();
        cx.spawn_in(window, async move |_, _| {
            let Some(path) = chosen.await else { return };
            let folder = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
            let mut exported = Vec::new();
            for (id, data) in images {
                let Some(data) = data else { continue };
                let file_name = format!("{id}.{}", openarc_core::notes::export_image_extension(&data));
                let attachments = folder.join(openarc_core::notes::ATTACHMENTS_FOLDER);
                if std::fs::create_dir_all(&attachments)
                    .and_then(|()| std::fs::write(attachments.join(&file_name), &*data))
                    .is_ok()
                {
                    exported.push(openarc_core::notes::CoreNoteExportImage { id, file_name });
                }
            }
            let body = openarc_core::notes::export_body(&markdown, &exported);
            if let Err(error) = std::fs::write(&path, openarc_core::notes::export_document(&title, &body)) {
                log::error!("exporting the note failed: {error}");
            }
        })
        .detach();
    }

    // MARK: Layout

    fn image(&mut self, id: &str) -> Option<Arc<RenderImage>> {
        if let Some(image) = self.images.get(id) {
            return image.clone();
        }
        let data = self.unsaved_images.get(id).map(|data| Arc::new(data.clone())).or_else(|| (self.image_data)(id));
        let image = data.and_then(|data| crate::ui::favicons::decode(&data));
        self.images.insert(id.to_owned(), image.clone());
        image
    }

    fn layout(&mut self, window: &mut Window) -> Rc<NoteLayout> {
        let colors = Colors::for_theme(&self.theme);
        let width = self.size.width;
        let side = MINIMUM_SIDE_INSET.max((width - COLUMN_WIDTH) / 2.);
        let column = (width - side * 2.).max(px(100.));
        let title_width = column - TITLE_TEXT_INSET * 2.;
        // The title: one paragraph in the title's font, its field at least 38 pt high.
        let title = self.layout_area(Field::Title, title_width, colors, window);
        let title_text_height = title.paragraphs.iter().map(|paragraph| paragraph.height).sum::<Pixels>();
        let title_height = (title_text_height + px(4.)).max(px(38.)).ceil();
        let body_top = TOP_INSET + title_height + TITLE_GAP;
        let body = self.layout_area(Field::Body, column, colors, window);
        let body_height = body.paragraphs.last().map_or(px(0.), |paragraph| paragraph.top + paragraph.height);
        // The text view's inset lies under the text as above it; it fills the page at least.
        let height = (body_top + body_height + body_top).max(self.size.height);
        Rc::new(NoteLayout {
            title: AreaLayout { right: title_width, ..title },
            body: AreaLayout { right: column, ..body },
            title_bounds: Bounds::new(point(side + TITLE_TEXT_INSET, TOP_INSET), size(title_width, title_height)),
            body_bounds: Bounds::new(point(side, body_top), size(column, body_height.max(px(20.)))),
            height,
        })
    }

    /// A field's paragraphs from its own top left, wrapped to `width`.
    fn layout_area(&mut self, field: Field, width: Pixels, colors: Colors, window: &mut Window) -> AreaLayout {
        let document = self.area(field).document.clone();
        let marked = self.area(field).marked.clone();
        let numbers = document.list_numbers();
        let mut paragraphs = Vec::new();
        let mut top = px(0.);
        let ranges = document.paragraph_ranges();
        for (index, range) in ranges.iter().enumerate() {
            let block = document.block(index);
            let style = match field {
                Field::Title => BlockStyle {
                    size: TITLE_SIZE,
                    weight: FontWeight::BOLD,
                    before: px(0.),
                    after: px(0.),
                    indent: px(0.),
                },
                Field::Body => block_style(block),
            };
            let heading = matches!(block, CoreNoteBlock::Heading { .. });
            if index > 0 {
                top += style.before;
            }
            let text_system = window.text_system().clone();
            let metrics =
                text_system.shape_line("X".into(), style.size, &[run(1, font(style.weight, false), colors.text)], None);
            let (ascent, descent) = (metrics.ascent, metrics.descent);
            let natural = ascent + descent;
            // A text view takes the font's line height in whole points, and lays lines on whole device pixels, a half
            // rounding down.
            let scale = window.scale_factor();
            let line_height = if field == Field::Title {
                natural
            } else {
                (natural.round() * LINE_HEIGHT_MULTIPLE * scale - px(0.5)).ceil() / scale
            };
            // The baseline sits at the ascent times the multiple, the descent's share of the extra below it; GPUI
            // centers the glyphs in the line.
            let baseline = if field == Field::Title { ascent } else { ascent * LINE_HEIGHT_MULTIPLE };
            let shift = baseline - ascent - (line_height - natural) / 2.;
            // A picture alone in its paragraph shows at its size, narrowed to the column.
            let picture = document
                .runs(index)
                .first()
                .and_then(|(run_range, marks)| (run_range.len() == range.len()).then(|| marks.image.clone()).flatten());
            if let Some(id) = picture.filter(|_| field == Field::Body)
                && let Some(image) = self.image(&id)
            {
                let pixels = image.size(0);
                let (w, h) = (px(u32::from(pixels.width) as f32), px(u32::from(pixels.height) as f32));
                let scale = (width.min(MAXIMUM_IMAGE_WIDTH) / w).min(1.);
                let image_size = size((w * scale).floor(), (h * scale).floor());
                let line = text_system
                    .shape_text(
                        "\u{200B}".into(),
                        style.size,
                        &[run(3, font(style.weight, false), colors.text)],
                        Some(width),
                        None,
                    )
                    .ok()
                    .and_then(|mut lines| lines.pop())
                    .unwrap_or_default();
                paragraphs.push(ParagraphLayout {
                    range: range.clone(),
                    top,
                    height: image_size.height + descent * LINE_HEIGHT_MULTIPLE,
                    x: style.indent,
                    line_height: image_size.height + descent * LINE_HEIGHT_MULTIPLE,
                    // The picture stands on the line's baseline, the font's descent under it and a little of
                    // the line above it.
                    shift: px(-1.5),
                    after: style.after,
                    ascent,
                    descent,
                    line,
                    marker: None,
                    image: Some((image, image_size)),
                    inline: None,
                });
                top += image_size.height + descent * LINE_HEIGHT_MULTIPLE + style.after;
                continue;
            }
            let text = document.text()[range.clone()].replace(IMAGE_CHARACTER, "\u{200B}");
            let mut runs: Vec<TextRun> = Vec::new();
            for (run_range, marks) in document.runs(index) {
                let local = run_range.start - range.start..run_range.end - range.start;
                let bold = (marks.bold || heading) && field == Field::Body;
                let weight = if field == Field::Title {
                    style.weight
                } else if bold && style.weight < FontWeight::BOLD {
                    FontWeight::BOLD
                } else {
                    style.weight
                };
                let color = if marks.link.is_some() { colors.link } else { colors.text };
                let underlined = marks.underline || marks.link.is_some();
                let mut piece = TextRun {
                    len: local.len(),
                    font: font(weight, marks.italic && field == Field::Body),
                    color,
                    background_color: None,
                    underline: underlined.then_some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    strikethrough: marks.strike.then_some(StrikethroughStyle { thickness: px(1.), color: Some(color) }),
                };
                // The text the input method is composing is underlined.
                if let Some(marked) = &marked
                    && marked.start < run_range.end
                    && marked.end > run_range.start
                {
                    piece.underline = Some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false });
                }
                runs.push(piece);
            }
            let wrap = (width - style.indent).max(px(20.));
            // Pictures beside text: the editor breaks the lines itself, each picture a box in its line.
            let inline =
                (field == Field::Body && document.text()[range.clone()].contains(IMAGE_CHARACTER)).then(|| {
                    let paragraph_text = document.text()[range.clone()].to_owned();
                    let ids: Vec<(usize, String)> = document
                        .runs(index)
                        .iter()
                        .filter_map(|(run_range, marks)| {
                            marks.image.clone().map(|id| (run_range.start - range.start, id))
                        })
                        .collect();
                    let metrics = inline::Metrics { font_size: style.size, line_height, baseline, descent };
                    let mut picture = |offset: usize| {
                        let id = ids.iter().find(|(start, _)| *start == offset).map(|(_, id)| id.clone())?;
                        let image = self.image(&id)?;
                        let pixels = image.size(0);
                        let (w, h) = (px(u32::from(pixels.width) as f32), px(u32::from(pixels.height) as f32));
                        let scale = (wrap.min(MAXIMUM_IMAGE_WIDTH) / w).min(1.);
                        Some((image, size((w * scale).floor(), (h * scale).floor())))
                    };
                    inline::lay_out(&paragraph_text, &runs, wrap, &metrics, &mut picture, window)
                });
            let line = if inline.is_some() {
                WrappedLine::default()
            } else {
                text_system
                    .shape_text(text.into(), style.size, &runs, Some(wrap), None)
                    .ok()
                    .and_then(|mut lines| lines.pop())
                    .unwrap_or_default()
            };
            let lines = line.wrap_boundaries().len() + 1;
            let marker = openarc_core::notes::markdown::list_marker(block, numbers.get(index).copied().unwrap_or(1))
                .filter(|_| field == Field::Body)
                .map(|marker| {
                    let length = marker.len();
                    text_system.shape_line(
                        marker.into(),
                        style.size,
                        &[run(length, font(style.weight, false), colors.secondary)],
                        None,
                    )
                });
            let height = match &inline {
                Some(inline) => inline.iter().map(|line| line.height).sum(),
                None => line_height * lines as f32,
            };
            paragraphs.push(ParagraphLayout {
                range: range.clone(),
                top,
                height,
                x: style.indent,
                line_height,
                shift,
                after: style.after,
                ascent,
                descent,
                line,
                marker,
                image: None,
                inline,
            });
            top += height;
            // A paragraph's spacing after it, the last one's too.
            top += style.after;
        }
        if let Some(last) = paragraphs.last_mut()
            && field == Field::Body
        {
            // The view ends where the last line does; its spacing lies past it.
            let _ = last;
        }
        // The placeholder of an empty field, laid out as typed text is.
        let placeholder = document.is_empty().then(|| {
            let (text, size, weight) = match field {
                Field::Title => (untitled(), TITLE_SIZE, FontWeight::BOLD),
                Field::Body => (ts("browser.notes.body_placeholder"), BODY_SIZE, FontWeight::NORMAL),
            };
            window
                .text_system()
                .shape_text(
                    text.into(),
                    size,
                    &[run(text.len(), font(weight, false), colors.placeholder)],
                    Some(width),
                    None,
                )
                .ok()
                .and_then(|mut lines| lines.pop())
                .unwrap_or_default()
        });
        AreaLayout { paragraphs, placeholder, right: width }
    }

    /// Where a field's text starts in the content.
    fn field_origin(layout: &NoteLayout, field: Field) -> Point<Pixels> {
        match field {
            Field::Title => layout.title_bounds.origin,
            Field::Body => layout.body_bounds.origin,
        }
    }

    /// The caret's top left in the content and its line's height.
    fn caret_position(&self, field: Field, offset: usize) -> Option<(Point<Pixels>, Pixels)> {
        let layout = self.layout.as_ref()?;
        let origin = Self::field_origin(layout, field);
        let area = layout.area(field);
        let paragraph = area.paragraphs.iter().find(|paragraph| offset <= paragraph.range.end)?;
        let local = offset.saturating_sub(paragraph.range.start);
        if let Some((_, image_size)) = &paragraph.image {
            let x = if local == 0 { px(0.) } else { image_size.width };
            return Some((origin + point(paragraph.x + x, paragraph.top), paragraph.height));
        }
        if let Some(lines) = &paragraph.inline {
            let line = lines.iter().find(|line| local < line.range.end).or(lines.last())?;
            return Some((
                origin + point(paragraph.x + line.x_for(local), paragraph.top + line.top + line.text_top),
                paragraph.line_height,
            ));
        }
        let position = paragraph.line.position_for_index(local, paragraph.line_height).unwrap_or_default();
        Some((origin + point(paragraph.x + position.x, paragraph.top + position.y), paragraph.line_height))
    }

    /// Scrolls the least that shows the caret, as a text view keeps it in view while typing.
    fn scroll_to_caret(&mut self, window: &Window) {
        let field = self.focused(window);
        let Some((position, height)) = self.caret_position(field, self.area(field).caret()) else { return };
        let mut offset = self.scroll.offset();
        let viewport = self.size.height;
        // The text view keeps a wider band under the caret than above it.
        let (above, below) = (px(8.), px(32.));
        if position.y + offset.y < above {
            offset.y = above - position.y;
        } else if position.y + height + offset.y > viewport - below {
            offset.y = viewport - below - position.y - height;
        }
        offset.y = offset.y.min(px(0.));
        if offset != self.scroll.offset() {
            self.scroll.set_offset(offset);
        }
    }

    /// The text offset nearest a point in the content, in a field.
    fn index_at(&self, field: Field, position: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        Self::index_in(layout, field, self.area(field).document.text(), position)
    }

    /// [`Self::index_at`] for a layout of `text`.
    fn index_in(layout: &NoteLayout, field: Field, text: &str, position: Point<Pixels>) -> Option<usize> {
        let origin = Self::field_origin(layout, field);
        let local = position - origin;
        let area = layout.area(field);
        let first = area.paragraphs.first()?;
        let last = area.paragraphs.last()?;
        if local.y < first.top {
            return None;
        }
        if local.y >= last.top + last.height {
            return None;
        }
        // The paragraph whose lines, or the spacing after them, hold the point.
        let paragraph = area.paragraphs.iter().rev().find(|paragraph| local.y >= paragraph.top).unwrap_or(first);
        if let Some((_, image_size)) = &paragraph.image {
            let after = local.x - paragraph.x > image_size.width / 2.;
            return Some(if after { paragraph.range.end } else { paragraph.range.start });
        }
        let y = (local.y - paragraph.top).min(paragraph.height - px(1.)).max(px(0.));
        if let Some(lines) = &paragraph.inline {
            let last = lines.len().saturating_sub(1);
            let (row, line) = lines
                .iter()
                .enumerate()
                .find(|(_, line)| y < line.top + line.height)
                .or(lines.last().map(|line| (last, line)))?;
            let text = text.get(paragraph.range.clone()).unwrap_or_default();
            return Some(paragraph.range.start + line.index_for_x(local.x - paragraph.x, text, row == last));
        }
        let index =
            match paragraph.line.closest_index_for_position(point(local.x - paragraph.x, y), paragraph.line_height) {
                Ok(index) | Err(index) => index,
            };
        Some(paragraph.range.start + index.min(paragraph.range.len()))
    }

    /// The field and offset under a point in the content: the title above the text, else the text.
    fn hit(&self, position: Point<Pixels>) -> (Field, usize) {
        let Some(layout) = self.layout.as_ref() else { return (Field::Body, 0) };
        if position.y < layout.body_bounds.top() - TITLE_GAP / 2. {
            let index = self
                .index_at(Field::Title, position)
                .unwrap_or_else(|| if position.y < layout.title_bounds.top() { 0 } else { self.title.document.len() });
            return (Field::Title, index);
        }
        let index = self
            .index_at(Field::Body, position)
            .unwrap_or_else(|| if position.y < layout.body_bounds.top() { 0 } else { self.body.document.len() });
        (Field::Body, index)
    }

    /// The offsets of the wrapped line that holds an offset.
    fn visual_line(&self, field: Field, offset: usize) -> Option<Range<usize>> {
        let layout = self.layout.as_ref()?;
        let paragraph = layout.area(field).paragraphs.iter().find(|paragraph| offset <= paragraph.range.end)?;
        if let Some(lines) = &paragraph.inline {
            let local = offset - paragraph.range.start;
            let last = lines.len().saturating_sub(1);
            let row = lines.iter().position(|line| local < line.range.end).unwrap_or(last);
            let line = lines.get(row)?;
            let text = &self.area(field).document.text()[paragraph.range.clone()];
            let end = line.visible_end(text, row == last);
            return Some(paragraph.range.start + line.range.start..paragraph.range.start + end);
        }
        let mut starts = vec![0];
        for boundary in paragraph.line.wrap_boundaries() {
            starts.push(paragraph.line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index);
        }
        let local = offset - paragraph.range.start;
        let line = starts.iter().rposition(|start| *start <= local).unwrap_or(0);
        let start = starts[line];
        let end = starts.get(line + 1).copied().unwrap_or(paragraph.range.len());
        // A wrapped line ends before the space it broke at.
        let end = if line + 1 < starts.len() {
            let text = &self.area(field).document.text()[paragraph.range.start + start..paragraph.range.start + end];
            start + text.trim_end().len()
        } else {
            end
        };
        Some(paragraph.range.start + start..paragraph.range.start + end)
    }

    /// The selection's rectangles in the content.
    fn selection_rects(&self, field: Field, selection: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let Some(layout) = self.layout.as_ref() else { return Vec::new() };
        Self::rects_in(layout, field, selection)
    }

    /// [`Self::selection_rects`] in a layout.
    fn rects_in(layout: &NoteLayout, field: Field, selection: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let origin = Self::field_origin(layout, field);
        let area = layout.area(field);
        let mut rects = Vec::new();
        for paragraph in &area.paragraphs {
            let range = &paragraph.range;
            if selection.end < range.start || selection.start > range.end {
                continue;
            }
            // A selected line break reaches the column's edge.
            let through_break = selection.end > range.end;
            if let Some((_, image_size)) = &paragraph.image {
                if selection.start <= range.start && selection.end >= range.end {
                    rects.push(Bounds::new(origin + point(paragraph.x, paragraph.top), *image_size));
                }
                continue;
            }
            let start = selection.start.max(range.start) - range.start;
            let end = selection.end.min(range.end) - range.start;
            if let Some(lines) = &paragraph.inline {
                for (row, line) in lines.iter().enumerate() {
                    let last_row = row + 1 == lines.len();
                    let (line_start, line_end) = (line.range.start, line.range.end);
                    if end < line_start || start > line_end || (start == line_end && !last_row) {
                        continue;
                    }
                    let x1 = line.x_for(start.max(line_start));
                    let reaches_edge = (last_row && through_break) || (!last_row && end >= line_end);
                    let x2 = if reaches_edge { area.right - paragraph.x } else { line.x_for(end.min(line_end)) };
                    if x2 <= x1 && !reaches_edge {
                        continue;
                    }
                    let height = line.height + if last_row { paragraph.after } else { px(0.) };
                    rects.push(Bounds::new(
                        origin + point(paragraph.x + x1, paragraph.top + line.top),
                        size((x2 - x1).max(px(4.)), height),
                    ));
                }
                continue;
            }
            let line = &paragraph.line;
            let mut starts = vec![0usize];
            for boundary in line.wrap_boundaries() {
                starts.push(line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index);
            }
            for (row, line_start) in starts.iter().enumerate() {
                let line_end = starts.get(row + 1).copied().unwrap_or(range.len());
                let last_row = row + 1 == starts.len();
                if end < *line_start || start > line_end || (start == line_end && !last_row) {
                    continue;
                }
                let base = line.unwrapped_layout.x_for_index(*line_start);
                let x1 = line.unwrapped_layout.x_for_index(start.max(*line_start)) - base;
                let reaches_edge = (last_row && through_break) || (!last_row && end > line_end);
                let x2 = if reaches_edge {
                    area.right - paragraph.x
                } else {
                    line.unwrapped_layout.x_for_index(end.min(line_end)) - base
                };
                if x2 <= x1 && !reaches_edge {
                    continue;
                }
                let y = paragraph.top + paragraph.line_height * row as f32;
                let height = paragraph.line_height + if last_row { paragraph.after } else { px(0.) };
                rects.push(Bounds::new(origin + point(paragraph.x + x1, y), size((x2 - x1).max(px(4.)), height)));
            }
        }
        rects
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.missing {
            return;
        }
        let position = event.position - self.origin;
        let (field, index) = self.hit(position);
        // A click on a link opens it.
        if field == Field::Body
            && event.click_count == 1
            && !event.modifiers.shift
            && let Some(link) = self.link_at_point(position)
        {
            cx.emit(NoteEditorEvent::OpenLink(link));
            return;
        }
        self.coalescing = false;
        let extend = event.modifiers.shift && field == self.focused(window);
        self.focus_field(field, window, cx);
        let area = self.area_mut(field);
        area.goal_x = None;
        match event.click_count {
            2 => {
                let text = area.document.text();
                let word = text
                    .split_word_bound_indices()
                    .find(|(start, word)| *start <= index && index < start + word.len())
                    .map(|(start, word)| start..start + word.len())
                    .unwrap_or(index..index);
                area.select(word.start, word.end);
            }
            3 => {
                let paragraph = area.document.paragraph_at(index);
                let range = area.document.paragraph_range(paragraph);
                let end = (range.end + 1).min(area.document.len());
                area.select(range.start, end);
            }
            _ => {
                let anchor = if extend { area.anchor() } else { index };
                area.select(anchor, index);
            }
        }
        self.selecting = Some(field);
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.selecting else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.selecting = None;
            return;
        }
        let position = event.position - self.origin;
        let index = self.index_at(field, position).unwrap_or_else(|| {
            let layout = self.layout.as_ref();
            let top = layout.map_or(px(0.), |layout| Self::field_origin(layout, field).y);
            if position.y < top { 0 } else { self.area(field).document.len() }
        });
        let area = self.area_mut(field);
        let anchor = area.anchor();
        area.select(anchor, index);
        cx.notify();
    }

    fn link_at_point(&self, position: Point<Pixels>) -> Option<String> {
        let index = self.index_at(Field::Body, position)?;
        // The character the point is on, not the boundary after it.
        let (caret, _) = self.caret_position(Field::Body, index)?;
        let on = if position.x < caret.x { self.body.previous_boundary(index) } else { index };
        self.body.document.link_at(on).map(str::to_owned)
    }

    /// Where the format bar sits in the editor: above the selection, or below it where above would cover the
    /// title; `None` without a selection in the text.
    fn format_bar_origin(&self, window: &Window) -> Option<Point<Pixels>> {
        // The text keeps the keyboard's place while the command bar or a menu has it, as the AppKit text view stays
        // its window's first responder.
        let in_text =
            self.body_focus.is_focused(window) || (self.field == Field::Body && !self.title_focus.is_focused(window));
        if self.body.selection.is_empty() || !in_text {
            return None;
        }
        let layout = self.layout.as_ref()?;
        let rects = self.selection_rects(Field::Body, &self.body.selection);
        let first = rects.first()?;
        let union = rects.iter().skip(1).fold(*first, |union, rect| union.union(rect));
        let scroll = self.scroll.offset();
        let width = format_bar_width();
        let mut origin = point(union.center().x - width / 2., union.top() - FORMAT_BAR_HEIGHT - px(8.)) + scroll;
        let title_bottom = layout.title_bounds.bottom() + scroll.y;
        if origin.y < px(8.).max(title_bottom + px(4.)) {
            origin.y = union.bottom() + px(8.) + scroll.y;
        }
        origin.x = origin.x.max(px(8.)).min((self.size.width - width - px(8.)).max(px(8.)));
        Some(origin)
    }

    fn render_format_bar(
        &self,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme;
        let selection = self.body.selection.clone();
        let document = &self.body.document;
        let block = document.block(document.paragraph_at(selection.start));
        let buttons: [(&str, &str, &str, bool); 8] = [
            ("textformat.size", ts("browser.notes.format.text"), "paragraph", false),
            ("bold", ts("browser.notes.format.bold"), "bold", document.has_mark(Mark::Bold, &selection)),
            ("italic", ts("browser.notes.format.italic"), "italic", document.has_mark(Mark::Italic, &selection)),
            (
                "underline",
                ts("browser.notes.format.underline"),
                "underline",
                document.has_mark(Mark::Underline, &selection),
            ),
            (
                "strikethrough",
                ts("browser.notes.format.strikethrough"),
                "strikethrough",
                document.has_mark(Mark::Strikethrough, &selection),
            ),
            (
                "list.bullet",
                ts("browser.notes.format.bulleted_list"),
                "bulleted",
                matches!(block, CoreNoteBlock::Bulleted { .. }),
            ),
            (
                "list.number",
                ts("browser.notes.format.numbered_list"),
                "numbered",
                matches!(block, CoreNoteBlock::Numbered { .. }),
            ),
            ("link", ts("browser.notes.format.link"), "link", document.link_at(selection.start).is_some()),
        ];
        let style = ButtonStyle {
            width: None,
            size: px(28.),
            corner_radius: px(9.),
            symbol_size: 13.5,
            symbol_weight: Weight::Semibold,
            foreground: theme.secondary_text,
            hover_background: theme.row_hover,
            pressed_background: None,
            resting_background: None,
            pressed_foreground: None,
            disabled_foreground: None,
            pressed_scale: 1.,
            hover_curve: crate::ui::motion::Curve::HOVER,
            press_curve: crate::ui::motion::Curve::PRESS,
            swallows_press: false,
        };
        let mut x = px(4.);
        let mut children = Vec::new();
        for (index, (symbol_name, title, id, on)) in buttons.into_iter().enumerate() {
            if index == 1 || index == 5 || index == 7 {
                x += px(4.);
            }
            let button =
                chrome_button(("note-format", index), symbol_name, style, PressEffect::None, true, &theme, window, cx)
                    .role(Role::Button)
                    .accessibility_id(format!("browser.note.format.{id}"))
                    .aria_label(title)
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        let block = match index {
                            0 => {
                                let position = event.position();
                                this.show_paragraph_menu(position, window, cx);
                                return;
                            }
                            1 => return this.toggle(Mark::Bold, window, cx),
                            2 => return this.toggle(Mark::Italic, window, cx),
                            3 => return this.toggle(Mark::Underline, window, cx),
                            4 => return this.toggle(Mark::Strikethrough, window, cx),
                            5 => CoreNoteBlock::Bulleted { level: 0 },
                            6 => CoreNoteBlock::Numbered { level: 0 },
                            _ => return this.edit_link(window, cx),
                        };
                        this.set_block(block, window, cx);
                    }));
            children.push(
                div()
                    .absolute()
                    .left(x)
                    .top(px(3.))
                    .w(FORMAT_BUTTON_WIDTH - px(2.))
                    .h(px(26.))
                    .rounded(px(5.))
                    .when(on, |slot| slot.bg(theme.chrome_button_pressed_background))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(button),
            );
            x += FORMAT_BUTTON_WIDTH;
        }
        div()
            .id("browser.note.format-bar")
            .role(Role::Toolbar)
            .accessibility_id("browser.note.format-bar")
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(format_bar_width())
            .h(FORMAT_BAR_HEIGHT)
            .rounded(px(8.))
            .bg(theme.command_bar_panel_tint)
            // 18 % black, a Gaussian of 8 pt, 2 pt down.
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.18),
                offset: point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The border is drawn over the bar, as AppKit strokes it, and takes no room.
            .child(div().absolute().inset_0().rounded(px(8.)).border_1().border_color(theme.command_bar_panel_border))
            .children(children)
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, layout: &NoteLayout, window: &mut Window, cx: &mut Context<Self>) {
        self.origin = bounds.origin;
        let colors = Colors::for_theme(&self.theme);
        let active = window.is_window_active();
        let focused = self.focused(window);
        let has_focus = self.contains_focus(window);
        for field in [Field::Title, Field::Body] {
            let area = self.area(field);
            let origin = bounds.origin + Self::field_origin(layout, field);
            // The selection, grey in a window in the background or a field without the keyboard.
            if !area.selection.is_empty() {
                let color =
                    if active && has_focus && focused == field { colors.selection } else { colors.inactive_selection };
                for rect in self.selection_rects(field, &area.selection) {
                    window.paint_quad(fill(rect + bounds.origin, color));
                }
            }
            let area_layout = layout.area(field);
            if let Some(placeholder) = &area_layout.placeholder {
                let paragraph = area_layout.paragraphs.first();
                let (line_height, shift) =
                    paragraph.map_or((px(20.), px(0.)), |paragraph| (paragraph.line_height, paragraph.shift));
                placeholder
                    .paint(origin + point(px(0.), shift), line_height, gpui::TextAlign::Left, None, window, cx)
                    .ok();
            }
            for paragraph in &area_layout.paragraphs {
                let top_left = origin + point(paragraph.x, paragraph.top);
                if let Some((image, image_size)) = &paragraph.image {
                    let top_left = top_left + point(px(0.), paragraph.shift);
                    window
                        .paint_image(
                            Bounds::new(top_left, *image_size),
                            Bounds::new(top_left, *image_size),
                            Default::default(),
                            image.clone(),
                            0,
                            false,
                        )
                        .ok();
                    continue;
                }
                if let Some(lines) = &paragraph.inline {
                    for line in lines {
                        for piece in &line.pieces {
                            match piece {
                                inline::Piece::Text { x, line: shaped, .. } => {
                                    shaped
                                        .paint(
                                            top_left + point(*x, line.top + line.text_top + paragraph.shift),
                                            paragraph.line_height,
                                            gpui::TextAlign::Left,
                                            None,
                                            window,
                                            cx,
                                        )
                                        .ok();
                                }
                                inline::Piece::Picture { x, image, size: picture, .. } => {
                                    let at = top_left + point(*x, line.top + line.baseline - picture.height);
                                    window
                                        .paint_image(
                                            Bounds::new(at, *picture),
                                            Bounds::new(at, *picture),
                                            Default::default(),
                                            image.clone(),
                                            0,
                                            false,
                                        )
                                        .ok();
                                }
                            }
                        }
                    }
                }
                paragraph
                    .line
                    .paint(
                        top_left + point(px(0.), paragraph.shift),
                        paragraph.line_height,
                        gpui::TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .ok();
                if let Some(marker) = &paragraph.marker {
                    let x = top_left.x - MARKER_GAP - marker.width;
                    // On the first line's baseline, which a picture in it lowers.
                    let first =
                        paragraph.inline.as_ref().and_then(|lines| lines.first()).map_or(px(0.), |line| line.text_top);
                    marker
                        .paint(
                            point(x, top_left.y + first + paragraph.shift),
                            paragraph.line_height,
                            gpui::TextAlign::Left,
                            None,
                            window,
                            cx,
                        )
                        .ok();
                }
            }
        }
        self.paint_marked(bounds.origin, window);
        if has_focus {
            crate::ui::text_services::set_checks(self.checks, cx);
            crate::ui::text_services::set_undo_names(
                self.undo.last().map(|step| step.name),
                self.redo.last().map(|step| step.name),
                cx,
            );
        }
        // The caret, in the key window only.
        if active && has_focus {
            let area = self.area(focused);
            if area.selection.is_empty()
                && let Some((position, line_height)) = self.caret_position(focused, area.caret())
            {
                let paragraph =
                    layout.area(focused).paragraphs.iter().find(|paragraph| area.caret() <= paragraph.range.end);
                let (height, top) = paragraph.map_or((line_height, px(0.)), |paragraph| {
                    let height = paragraph.ascent + paragraph.descent;
                    (height, (paragraph.line_height - height) / 2. + paragraph.shift)
                });
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + position + point(px(0.), top), size(px(2.), height)),
                    colors.caret,
                ));
            }
        }
        let focus = match focused {
            Field::Title => self.title_focus.clone(),
            Field::Body => self.body_focus.clone(),
        };
        window.handle_input(&focus, ElementInputHandler::new(bounds, cx.entity()), cx);
        if has_focus {
            self.offer_writing_tools(window);
        } else {
            self.withdraw_writing_tools();
        }
    }

    fn render_missing(&self) -> gpui::AnyElement {
        let theme = self.theme;
        div()
            .id("browser.note.missing")
            .role(Role::Group)
            .accessibility_id("browser.note.missing")
            .aria_label(crate::ui::settings::strings::t("browser.notes.missing_title"))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .child(crate::ui::settings::strings::t("browser.notes.missing_title")),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.secondary_text)
                    .child(crate::ui::settings::strings::t("browser.notes.missing_message")),
            )
            .into_any_element()
    }
}

fn run(len: usize, font: Font, color: Hsla) -> TextRun {
    TextRun { len, font, color, background_color: None, underline: None, strikethrough: None }
}

fn format_bar_width() -> Pixels {
    FORMAT_BUTTON_WIDTH * 8. + px(16.)
}

impl EntityInputHandler for NoteEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.area(self.focused(window)).document.text();
        let range = utf16_to_byte(text, range_utf16.start)..utf16_to_byte(text, range_utf16.end);
        actual_range.replace(byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end));
        Some(text[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, window: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let area = self.area(self.focused(window));
        let text = area.document.text();
        Some(UTF16Selection {
            range: byte_to_utf16(text, area.selection.start)..byte_to_utf16(text, area.selection.end),
            reversed: area.reversed,
        })
    }

    fn marked_text_range(&self, window: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let area = self.area(self.focused(window));
        let text = area.document.text();
        area.marked.as_ref().map(|range| byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        self.area_mut(field).marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = self.focused(window);
        let text = self.area(field).document.text();
        let range = range_utf16.map(|range| utf16_to_byte(text, range.start)..utf16_to_byte(text, range.end));
        // Return and Tab come as text from the input method only while it composes; the keys have actions.
        if new_text == "\n" || new_text == "\r" {
            self.newline(window, cx);
            return;
        }
        self.insert(field, range, new_text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = self.focused(window);
        let area = self.area_mut(field);
        let text = area.document.text();
        let range = range_utf16
            .map(|range| utf16_to_byte(text, range.start)..utf16_to_byte(text, range.end))
            .or(area.marked.clone())
            .unwrap_or(area.selection.clone());
        let marks = area.document.typing_marks(range.start);
        area.document.replace(range.clone(), new_text, &marks);
        area.marked = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let selected = new_selected_range_utf16
            .map(|selected| {
                range.start + utf16_to_byte(new_text, selected.start)
                    ..range.start + utf16_to_byte(new_text, selected.end)
            })
            .unwrap_or(range.start + new_text.len()..range.start + new_text.len());
        area.select(selected.start, selected.end);
        self.changed(field, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let field = self.focused(window);
        let text = self.area(field).document.text();
        let start = utf16_to_byte(text, range_utf16.start);
        let (position, height) = self.caret_position(field, start)?;
        Some(Bounds::new(bounds.origin + position, size(px(1.), height)))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let field = self.focused(window);
        let index = self.index_at(field, position - self.origin)?;
        Some(byte_to_utf16(self.area(field).document.text(), index))
    }
}

impl Focusable for NoteEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        match self.field {
            Field::Title => self.title_focus.clone(),
            Field::Body => self.body_focus.clone(),
        }
    }
}

impl Render for NoteEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let root = div()
            .id("browser.note.editor")
            .role(Role::Group)
            .accessibility_id("browser.note.editor")
            .size_full()
            .relative()
            // The page frame's corners, so what lies behind them shows, the blurred background too; where the frame
            // is square (full screen, under a pane's bar) its own fill is the same color.
            .rounded(theme::CONTENT_RADIUS)
            .bg(theme.content_background)
            .font_family(theme::ui_font_family());
        if self.missing {
            return root.child(self.render_missing());
        }
        let layout = self.layout(window);
        self.layout = Some(layout.clone());
        if std::mem::take(&mut self.reveal_caret) {
            self.scroll_to_caret(window);
        }
        let entity = cx.entity();
        let format_bar =
            self.format_bar_origin(window).map(|origin| self.render_format_bar(origin, window, cx).into_any_element());
        let menu_style = ButtonStyle {
            width: None,
            size: px(28.),
            corner_radius: px(9.),
            symbol_size: 13.5,
            symbol_weight: Weight::Semibold,
            foreground: theme.secondary_text,
            hover_background: theme.row_hover,
            pressed_background: None,
            resting_background: None,
            pressed_foreground: None,
            disabled_foreground: None,
            pressed_scale: 1.,
            hover_curve: crate::ui::motion::Curve::HOVER,
            press_curve: crate::ui::motion::Curve::PRESS,
            swallows_press: false,
        };
        let menu =
            chrome_button("browser.note.menu", "ellipsis", menu_style, PressEffect::None, true, &theme, window, cx)
                .role(Role::Button)
                .accessibility_id("browser.note.menu")
                .aria_label(crate::ui::settings::strings::t("browser.note.menu"))
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    let position = point(this.size.width - px(44.), px(44.));
                    let _ = event;
                    this.show_menu(position, window, cx);
                }));
        let title_bounds = layout.title_bounds;
        let body_bounds = layout.body_bounds;
        let painted = layout.clone();
        root.key_context(KEY_CONTEXT)
            .map(|root| Self::text_service_actions(root, cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|this, _: &Backspace, window, cx| this.backspace(window, cx)))
            .on_action(cx.listener(|this, _: &Delete, window, cx| this.delete_forward(window, cx)))
            .on_action(cx.listener(|this, _: &DeleteWordBackward, window, cx| {
                let field = this.focused(window);
                let area = this.area(field);
                let range = if area.selection.is_empty() {
                    area.previous_word(area.caret())..area.caret()
                } else {
                    area.selection.clone()
                };
                this.delete_range(field, range, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteToLineStart, window, cx| {
                let field = this.focused(window);
                let caret = this.area(field).caret();
                let start = this.visual_line(field, caret).map_or(caret, |line| line.start);
                this.delete_range(field, start..caret, cx);
            }))
            .on_action(cx.listener(|this, _: &Left, window, cx| this.horizontal(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &Right, window, cx| this.horizontal(true, false, window, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| this.horizontal(false, true, window, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| this.horizontal(true, true, window, cx)))
            .on_action(cx.listener(|this, _: &Up, window, cx| this.vertical(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &Down, window, cx| this.vertical(true, false, window, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, window, cx| this.vertical(false, true, window, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, window, cx| this.vertical(true, true, window, cx)))
            .on_action(cx.listener(|this, _: &WordLeft, window, cx| this.word(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &WordRight, window, cx| this.word(true, false, window, cx)))
            .on_action(cx.listener(|this, _: &SelectWordLeft, window, cx| this.word(false, true, window, cx)))
            .on_action(cx.listener(|this, _: &SelectWordRight, window, cx| this.word(true, true, window, cx)))
            .on_action(cx.listener(|this, _: &LineStart, window, cx| this.line_edge(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &LineEnd, window, cx| this.line_edge(true, false, window, cx)))
            .on_action(cx.listener(|this, _: &SelectLineStart, window, cx| this.line_edge(false, true, window, cx)))
            .on_action(cx.listener(|this, _: &SelectLineEnd, window, cx| this.line_edge(true, true, window, cx)))
            .on_action(cx.listener(|this, _: &DocumentStart, window, cx| this.document_edge(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &DocumentEnd, window, cx| this.document_edge(true, false, window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectDocumentStart, window, cx| this.document_edge(false, true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectDocumentEnd, window, cx| this.document_edge(true, true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Newline, window, cx| this.newline(window, cx)))
            .on_action(cx.listener(|this, _: &Indent, window, cx| this.indent(1, window, cx)))
            .on_action(cx.listener(|this, _: &Outdent, window, cx| this.indent(-1, window, cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .on_action(cx.listener(|this, _: &Bold, window, cx| this.toggle(Mark::Bold, window, cx)))
            .on_action(cx.listener(|this, _: &Italic, window, cx| this.toggle(Mark::Italic, window, cx)))
            .on_action(cx.listener(|this, _: &Underline, window, cx| this.toggle(Mark::Underline, window, cx)))
            .on_action(cx.listener(|this, _: &Strikethrough, window, cx| this.toggle(Mark::Strikethrough, window, cx)))
            .on_action(cx.listener(|this, _: &EditLink, window, cx| this.edit_link(window, cx)))
            .on_action(
                cx.listener(|this, _: &TextBlock, window, cx| this.set_block(CoreNoteBlock::Paragraph, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Heading1, window, cx| {
                this.set_block(CoreNoteBlock::Heading { level: 1 }, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Heading2, window, cx| {
                this.set_block(CoreNoteBlock::Heading { level: 2 }, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Heading3, window, cx| {
                this.set_block(CoreNoteBlock::Heading { level: 3 }, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NumberedList, window, cx| {
                this.set_block(CoreNoteBlock::Numbered { level: 0 }, window, cx)
            }))
            .on_action(cx.listener(|this, _: &BulletedList, window, cx| {
                this.set_block(CoreNoteBlock::Bulleted { level: 0 }, window, cx)
            }))
            .on_action(cx.listener(|this, _: &text_input::SelectAll, window, cx| {
                let field = this.focused(window);
                let length = this.area(field).document.len();
                this.move_to(field, 0, false, cx);
                this.move_to(field, length, true, cx);
            }))
            .on_action(cx.listener(|this, _: &text_input::Copy, window, cx| this.copy(window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Cut, window, cx| this.cut(window, cx)))
            .on_action(cx.listener(|this, _: &text_input::Paste, window, cx| this.paste(false, window, cx)))
            .on_action(cx.listener(|this, _: &PasteAsPlainText, window, cx| this.paste(true, window, cx)))
            .child(
                div()
                    .id("browser.note.scroll")
                    .absolute()
                    .inset_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_drop(cx.listener(Self::drop_pictures))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::show_context_menu))
                    .on_mouse_move(cx.listener(Self::mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = None))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(layout.height)
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, (), window, cx| {
                                        entity.update(cx, |this, cx| this.paint(bounds, &painted, window, cx));
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .child(
                                div()
                                    .id("browser.note.title")
                                    .role(Role::TextInput)
                                    .accessibility_id("browser.note.title")
                                    .aria_label(crate::ui::settings::strings::t("browser.archive.column_title"))
                                    .aria_value(self.title.document.text().to_owned())
                                    .track_focus(&self.title_focus)
                                    .absolute()
                                    .left(title_bounds.left())
                                    .top(title_bounds.top())
                                    .w(title_bounds.size.width)
                                    .h(title_bounds.size.height),
                            )
                            .child(
                                div()
                                    .id("browser.note.text")
                                    .role(Role::MultilineTextInput)
                                    .accessibility_id("browser.note.text")
                                    .aria_label(crate::ui::settings::strings::t("browser.notes.format.text"))
                                    .aria_value(self.body.document.text().to_owned())
                                    .track_focus(&self.body_focus)
                                    .absolute()
                                    .left(body_bounds.left())
                                    .top(body_bounds.top())
                                    .w(body_bounds.size.width)
                                    .h(body_bounds.size.height),
                            ),
                    ),
            )
            .child(div().absolute().top(px(12.)).right(px(16.)).child(menu))
            .children(format_bar)
    }
}

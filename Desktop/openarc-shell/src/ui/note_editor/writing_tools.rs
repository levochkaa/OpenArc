//! Writing Tools in a note, as the Mac app's `NSTextView` has them: the window's view carries an
//! `NSWritingToolsCoordinator` (`openarc_native::writing_tools`), and the note with the keyboard answers it from what
//! it last drew: its field's text and selection, where the text is, and the changes Writing Tools makes, which come
//! back into the note as one undo step each. The context menu's Show Writing Tools, Proofread and Rewrite run the
//! app menus' own items.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use gpui::{Context, Pixels, Point, Window, point, px};
use openarc_native::writing_tools::WritingToolsHost;

use super::{Field, NoteEditor, NoteLayout};
use crate::notes::document::{byte_to_utf16, utf16_to_byte};

/// A change Writing Tools asks of the note.
pub(super) enum Edit {
    Replace(Field, Range<usize>, String),
    Select(Field, Range<usize>),
}

/// What the note last drew, which Writing Tools reads between frames.
struct Shown {
    layout: Rc<NoteLayout>,
    field: Field,
    text: String,
    selection: Range<usize>,
    /// The content's top left in the window.
    origin: Point<Pixels>,
}

pub(super) struct Host {
    shown: RefCell<Option<Shown>>,
    edits: async_channel::Sender<Edit>,
    /// Whether the window's view took a coordinator: Writing Tools is there.
    available: Cell<bool>,
}

impl Host {
    pub(super) fn new(edits: async_channel::Sender<Edit>) -> Rc<Self> {
        Rc::new(Self { shown: RefCell::new(None), edits, available: Cell::new(false) })
    }

    pub(super) fn is_available(&self) -> bool {
        self.available.get()
    }
}

impl WritingToolsHost for Host {
    fn text(&self) -> Option<(String, Range<usize>)> {
        let shown = self.shown.borrow();
        let shown = shown.as_ref()?;
        let text = &shown.text;
        let selection = byte_to_utf16(text, shown.selection.start)..byte_to_utf16(text, shown.selection.end);
        Some((text.replace(super::IMAGE_CHARACTER, "\u{FFFC}"), selection))
    }

    fn replace(&self, range: Range<usize>, replacement: &str) {
        let mut shown = self.shown.borrow_mut();
        let Some(shown) = shown.as_mut() else { return };
        let bytes = utf16_to_byte(&shown.text, range.start)..utf16_to_byte(&shown.text, range.end);
        // Later questions count from the text as changed, before the note draws it.
        shown.text.replace_range(bytes.clone(), replacement);
        let end = bytes.start + replacement.len();
        shown.selection = end..end;
        self.edits.try_send(Edit::Replace(shown.field, bytes, replacement.to_owned())).ok();
    }

    fn select(&self, range: Range<usize>) {
        let mut shown = self.shown.borrow_mut();
        let Some(shown) = shown.as_mut() else { return };
        let bytes = utf16_to_byte(&shown.text, range.start)..utf16_to_byte(&shown.text, range.end);
        shown.selection = bytes.clone();
        self.edits.try_send(Edit::Select(shown.field, bytes)).ok();
    }

    fn rects(&self, range: Range<usize>) -> Vec<(f64, f64, f64, f64)> {
        let shown = self.shown.borrow();
        let Some(shown) = shown.as_ref() else { return Vec::new() };
        let bytes = utf16_to_byte(&shown.text, range.start)..utf16_to_byte(&shown.text, range.end);
        let value = |pixels: Pixels| f64::from(f32::from(pixels));
        NoteEditor::rects_in(&shown.layout, shown.field, &bytes)
            .into_iter()
            .map(|rect| {
                let origin = rect.origin + shown.origin;
                (value(origin.x), value(origin.y), value(rect.size.width), value(rect.size.height))
            })
            .collect()
    }

    fn index_at(&self, x: f64, y: f64) -> Option<usize> {
        let shown = self.shown.borrow();
        let shown = shown.as_ref()?;
        let position = point(px(x as f32), px(y as f32)) - shown.origin;
        let index = NoteEditor::index_in(&shown.layout, shown.field, &shown.text, position)?;
        Some(byte_to_utf16(&shown.text, index))
    }

    fn set_active(&self, _active: bool) {}
}

impl NoteEditor {
    /// After drawing with the keyboard: Writing Tools reads this frame's text, and this note answers it.
    pub(super) fn offer_writing_tools(&mut self, window: &Window) {
        let Some(layout) = self.layout.clone() else { return };
        let field = self.focused(window);
        let area = self.area(field);
        *self.writing_tools.shown.borrow_mut() = Some(Shown {
            layout,
            field,
            text: area.document.text().to_owned(),
            selection: area.selection.clone(),
            origin: self.origin,
        });
        if let Some(view) = crate::platform::native_view(window) {
            let host: Rc<dyn WritingToolsHost> = self.writing_tools.clone();
            // SAFETY: the window's own view, on the main thread.
            let available = unsafe { openarc_native::writing_tools::attach(view, host) };
            self.writing_tools.available.set(available);
        }
    }

    /// Without the keyboard the note answers Writing Tools nothing.
    pub(super) fn withdraw_writing_tools(&mut self) {
        self.writing_tools.shown.borrow_mut().take();
    }

    /// A change Writing Tools made, into the note: one undo step, saved as typing is.
    pub(super) fn apply_writing_tools_edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        match edit {
            Edit::Replace(field, range, text) => {
                let area = self.area(field);
                if range.end > area.document.len()
                    || !area.document.text().is_char_boundary(range.start)
                    || !area.document.text().is_char_boundary(range.end)
                {
                    return;
                }
                self.undo_name = Some(crate::ui::settings::ts("browser.writing_tools.title"));
                self.snapshot(false);
                let area = self.area_mut(field);
                let marks = area.document.marks_at(range.start).clone();
                area.document.replace(range.clone(), &text, &marks);
                let end = range.start + text.len();
                area.select(end, end);
                self.changed(field, cx);
            }
            Edit::Select(field, range) => {
                let area = self.area_mut(field);
                if range.end <= area.document.len() {
                    area.select(range.start, range.end);
                    cx.notify();
                }
            }
        }
    }

    /// The context menu's Writing Tools items: the app menus' own, for the note with the keyboard.
    pub(super) fn perform_writing_tools(&mut self, title: &str) {
        openarc_native::writing_tools::perform(title);
    }
}

//! Edits one Easel, as the Mac app's `BrowserEaselEditor`: every change is one undo step, and the view saves the
//! document after each. The geometry comes from the core (`easels::geometry`); text is measured by the view.

use openarc_core::easels::{
    self as core, CoreEaselCapture, CoreEaselColor, CoreEaselContent, CoreEaselDocument, CoreEaselFont, CoreEaselImage,
    CoreEaselObject, CoreEaselPalette, CoreEaselPoint, CoreEaselRect, CoreEaselShape, CoreEaselShapeKind,
    CoreEaselSize, CoreEaselText, CoreEaselTextStyle,
};

/// The editor's tools, in the toolbar's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pointer,
    Image,
    Text,
    Circle,
    Rectangle,
    Arrow,
    Freehand,
}

impl Tool {
    pub const ALL: [Tool; 7] =
        [Tool::Pointer, Tool::Image, Tool::Text, Tool::Circle, Tool::Rectangle, Tool::Arrow, Tool::Freehand];

    /// The key that picks the tool on the canvas; the image picker has none.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Tool::Pointer => Some("v"),
            Tool::Image => None,
            Tool::Text => Some("t"),
            Tool::Circle => Some("o"),
            Tool::Rectangle => Some("r"),
            Tool::Arrow => Some("a"),
            Tool::Freehand => Some("p"),
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Tool::Pointer => "cursorarrow",
            Tool::Image => "photo",
            Tool::Text => "character",
            Tool::Circle => "circle",
            Tool::Rectangle => "square",
            Tool::Arrow => "arrow.up.right",
            Tool::Freehand => "scribble",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tool::Pointer => "Select",
            Tool::Image => "Image",
            Tool::Text => "Text",
            Tool::Circle => "Circle",
            Tool::Rectangle => "Rectangle",
            Tool::Arrow => "Arrow",
            Tool::Freehand => "Pen",
        }
    }

    /// Its accessibility identifier's last part, as the Mac app names it.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Pointer => "pointer",
            Tool::Image => "image",
            Tool::Text => "text",
            Tool::Circle => "circle",
            Tool::Rectangle => "rectangle",
            Tool::Arrow => "arrow",
            Tool::Freehand => "freehand",
        }
    }

    pub fn shape_kind(self) -> Option<CoreEaselShapeKind> {
        match self {
            Tool::Circle => Some(CoreEaselShapeKind::Circle),
            Tool::Rectangle => Some(CoreEaselShapeKind::Rectangle),
            Tool::Arrow => Some(CoreEaselShapeKind::Arrow),
            Tool::Freehand => Some(CoreEaselShapeKind::Freehand),
            _ => None,
        }
    }
}

/// How tall a text box of this width is, in Easel points: the view measures it with its fonts.
pub type Measure<'a> = &'a dyn Fn(&CoreEaselText, f64) -> f64;

pub struct EaselEditor {
    pub document: CoreEaselDocument,
    pub selected: Option<String>,
    pub tool: Tool,
    undo: Vec<(CoreEaselDocument, &'static str)>,
    redo: Vec<(CoreEaselDocument, &'static str)>,
    now: fn() -> f64,
}

pub fn text_of(object: &CoreEaselObject) -> Option<&CoreEaselText> {
    match &object.content {
        CoreEaselContent::Text { text } => Some(text),
        _ => None,
    }
}

pub fn shape_of(object: &CoreEaselObject) -> Option<&CoreEaselShape> {
    match &object.content {
        CoreEaselContent::Shape { shape } => Some(shape),
        _ => None,
    }
}

pub fn capture_of(object: &CoreEaselObject) -> Option<&CoreEaselCapture> {
    match &object.content {
        CoreEaselContent::Capture { capture } => Some(capture),
        _ => None,
    }
}

/// The picture file an object shows.
pub fn file_name(object: &CoreEaselObject) -> Option<&str> {
    match &object.content {
        CoreEaselContent::Image { image } => Some(&image.file_name),
        CoreEaselContent::Capture { capture } => Some(&capture.file_name),
        _ => None,
    }
}

pub fn object<'a>(document: &'a CoreEaselDocument, id: &str) -> Option<&'a CoreEaselObject> {
    document.objects.iter().find(|object| object.id == id)
}

fn index(document: &CoreEaselDocument, id: &str) -> Option<usize> {
    document.objects.iter().position(|object| object.id == id)
}

/// A body text box's height before it holds anything.
pub fn empty_text_height() -> f64 {
    let metrics = core::font_metrics(CoreEaselFont::Clean, CoreEaselTextStyle::Body);
    (metrics.size * metrics.line_height).ceil() + 4.
}

impl EaselEditor {
    pub fn new(document: CoreEaselDocument) -> Self {
        Self::with_clock(document, crate::easels::now)
    }

    pub fn with_clock(document: CoreEaselDocument, now: fn() -> f64) -> Self {
        Self { document, selected: None, tool: Tool::Pointer, undo: Vec::new(), redo: Vec::new(), now }
    }

    pub fn selected_object(&self) -> Option<&CoreEaselObject> {
        self.selected.as_deref().and_then(|id| object(&self.document, id))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Takes a newer copy saved elsewhere, such as another window, without an undo step.
    pub fn replace_document(&mut self, newer: CoreEaselDocument) {
        if newer == self.document {
            return;
        }
        self.document = newer;
        self.drop_missing_selection();
    }

    fn drop_missing_selection(&mut self) {
        if self.selected.as_deref().is_some_and(|id| object(&self.document, id).is_none()) {
            self.selected = None;
        }
    }

    /// One undoable change; nothing is recorded when it changes nothing.
    pub fn change(&mut self, action: &'static str, body: impl FnOnce(&mut CoreEaselDocument)) -> bool {
        let mut next = self.document.clone();
        body(&mut next);
        if next == self.document {
            return false;
        }
        next.modified_at = (self.now)();
        let previous = std::mem::replace(&mut self.document, next);
        self.undo.push((previous, action));
        self.redo.clear();
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some((previous, action)) = self.undo.pop() else { return false };
        let current = std::mem::replace(&mut self.document, previous);
        self.redo.push((current, action));
        self.drop_missing_selection();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some((next, action)) = self.redo.pop() else { return false };
        let current = std::mem::replace(&mut self.document, next);
        self.undo.push((current, action));
        self.drop_missing_selection();
        true
    }

    // MARK: Objects

    pub fn insert(&mut self, object: CoreEaselObject, select: bool) -> String {
        let id = object.id.clone();
        self.change("Insert", |document| document.objects.push(object));
        if select {
            self.selected = Some(id.clone());
        }
        id
    }

    /// A shape dragged from one corner to the other; a click gives the default size.
    pub fn insert_shape(
        &mut self,
        kind: CoreEaselShapeKind,
        from: CoreEaselPoint,
        to: CoreEaselPoint,
        keeps_square: bool,
    ) -> String {
        let made = core::new_shape(kind, from, to, keeps_square);
        self.insert(
            CoreEaselObject {
                id: crate::session::new_id(),
                frame: made.frame,
                content: CoreEaselContent::Shape { shape: made.shape },
            },
            true,
        )
    }

    /// A pen stroke in Easel points; `None` for a stroke of one point. The pen stays on, and the stroke unselected.
    pub fn insert_drawing(&mut self, points: Vec<CoreEaselPoint>) -> Option<String> {
        let drawing = core::drawing(points)?;
        let shape = CoreEaselShape {
            kind: CoreEaselShapeKind::Freehand,
            color: CoreEaselColor::Black,
            points: drawing.points,
            arrow_start: CoreEaselPoint { x: 0., y: 0. },
            arrow_end: CoreEaselPoint { x: 1., y: 1. },
        };
        Some(self.insert(
            CoreEaselObject {
                id: crate::session::new_id(),
                frame: drawing.frame,
                content: CoreEaselContent::Shape { shape },
            },
            false,
        ))
    }

    /// A body text box 300 wide, its middle at `point`.
    pub fn insert_text(&mut self, point: CoreEaselPoint, string: &str) -> String {
        let height = empty_text_height();
        self.insert(
            CoreEaselObject {
                id: crate::session::new_id(),
                frame: CoreEaselRect { x: point.x, y: point.y - height / 2., width: 300., height },
                content: CoreEaselContent::Text {
                    text: CoreEaselText {
                        string: string.to_owned(),
                        style: CoreEaselTextStyle::Body,
                        font: CoreEaselFont::Clean,
                        is_title: false,
                        formats: Vec::new(),
                    },
                },
            },
            true,
        )
    }

    /// A picture `size` points large, at most 400 wide, centered on `center`.
    pub fn insert_image(&mut self, file_name: String, size: CoreEaselSize, center: CoreEaselPoint) -> String {
        let fitted = core::fitted(size, 400.);
        self.insert(
            CoreEaselObject {
                id: crate::session::new_id(),
                frame: CoreEaselRect {
                    x: center.x - fitted.width / 2.,
                    y: center.y - fitted.height / 2.,
                    width: fitted.width,
                    height: fitted.height,
                },
                content: CoreEaselContent::Image { image: CoreEaselImage { file_name, alt_text: None } },
            },
            true,
        )
    }

    pub fn delete_selection(&mut self) {
        let Some(id) = self.selected.take() else { return };
        self.change("Delete", |document| document.objects.retain(|object| object.id != id));
    }

    /// A copy 20 points down and right; a copied title is ordinary text.
    pub fn duplicate_selection(&mut self) -> Option<String> {
        let mut copy = self.selected_object()?.clone();
        copy.id = crate::session::new_id();
        copy.frame = copy.frame.offset(20., 20.);
        if let CoreEaselContent::Text { text } = &mut copy.content {
            text.is_title = false;
        }
        Some(self.insert(copy, true))
    }

    pub fn bring_to_front(&mut self, id: &str) {
        self.change("Arrange", |document| {
            if let Some(index) = index(document, id) {
                let object = document.objects.remove(index);
                document.objects.push(object);
            }
        });
    }

    pub fn send_to_back(&mut self, id: &str) {
        self.change("Arrange", |document| {
            if let Some(index) = index(document, id) {
                let object = document.objects.remove(index);
                document.objects.insert(0, object);
            }
        });
    }

    pub fn set_frame(&mut self, frame: CoreEaselRect, id: &str, action: &'static str) {
        self.change(action, |document| {
            if let Some(index) = index(document, id) {
                document.objects[index].frame = core::normalized_frame(frame);
            }
        });
    }

    /// Puts the object as it is in `object` in place of its stored one, in one step.
    pub fn replace_object(&mut self, object: CoreEaselObject, action: &'static str) {
        self.change(action, |document| {
            if let Some(index) = index(document, &object.id) {
                document.objects[index] = object;
            }
        });
    }

    pub fn update_content(&mut self, id: &str, action: &'static str, body: impl FnOnce(&mut CoreEaselContent)) {
        self.change(action, |document| {
            if let Some(index) = index(document, id) {
                body(&mut document.objects[index].content);
            }
        });
    }

    pub fn set_color(&mut self, color: CoreEaselColor, id: &str) {
        self.update_content(id, "Color", |content| {
            if let CoreEaselContent::Shape { shape } = content {
                shape.color = color;
            }
        });
    }

    pub fn set_text(&mut self, string: &str, id: &str) {
        self.update_content(id, "Typing", |content| {
            if let CoreEaselContent::Text { text } = content {
                text.string = string.to_owned();
            }
        });
    }

    /// Typing ends: an empty box goes, unless it is the title; changed text keeps its new height.
    pub fn commit_text(&mut self, id: &str, string: &str, measure: Measure) {
        let Some(object) = object(&self.document, id) else { return };
        let Some(text) = text_of(object) else { return };
        if string.trim().is_empty() && !text.is_title {
            self.change("Typing", |document| document.objects.retain(|object| object.id != id));
            self.selected = None;
        } else if string != text.string {
            let mut text = text.clone();
            text.string = string.to_owned();
            let height = measure(&text, object.frame.width);
            self.change("Typing", |document| {
                if let Some(index) = index(document, id) {
                    document.objects[index].content = CoreEaselContent::Text { text };
                    document.objects[index].frame.height = height;
                }
            });
        }
    }

    /// The + and − of the text menu; false at the end of the range.
    pub fn step_text_style(&mut self, id: &str, larger: bool, measure: Measure) -> bool {
        let Some(style) =
            object(&self.document, id).and_then(text_of).and_then(|text| core::step_style(text.style, larger))
        else {
            return false;
        };
        self.update_content(id, "Text Style", |content| {
            if let CoreEaselContent::Text { text } = content {
                text.style = style;
            }
        });
        self.fit_text_height(id, measure);
        true
    }

    pub fn cycle_font(&mut self, id: &str, measure: Measure) {
        self.update_content(id, "Text Style", |content| {
            if let CoreEaselContent::Text { text } = content {
                text.font = core::next_font(text.font);
            }
        });
        self.fit_text_height(id, measure);
    }

    /// Makes the text the Easel's name, in place of the old title.
    pub fn make_title(&mut self, id: &str) {
        self.change("Title", |document| {
            for object in &mut document.objects {
                let is_title = object.id == id;
                if let CoreEaselContent::Text { text } = &mut object.content {
                    text.is_title = is_title;
                }
            }
        });
    }

    pub fn set_live(&mut self, live: bool, id: &str) {
        self.update_content(id, "Live Capture", |content| {
            if let CoreEaselContent::Capture { capture } = content {
                capture.is_live = live;
            }
        });
    }

    pub fn set_palette(&mut self, palette: CoreEaselPalette) {
        self.change("Color Palette", |document| document.palette = palette);
    }

    pub fn set_uses_alignment_guides(&mut self, uses: bool) {
        self.change("Alignment Guides", |document| document.uses_alignment_guides = uses);
    }

    /// A text box grows or shrinks to its lines, its width kept; no undo step of its own.
    pub fn fit_text_height(&mut self, id: &str, measure: Measure) {
        let Some(index) = index(&self.document, id) else { return };
        let object = &self.document.objects[index];
        let Some(text) = text_of(object) else { return };
        let height = measure(text, object.frame.width);
        if (height - object.frame.height).abs() > 0.5 {
            self.document.objects[index].frame.height = height;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> EaselEditor {
        EaselEditor::with_clock(crate::easels::new_document(Some("Plans".to_owned())), || 1000.)
    }

    fn point(x: f64, y: f64) -> CoreEaselPoint {
        CoreEaselPoint { x, y }
    }

    #[test]
    fn every_change_is_one_undo_step() {
        let mut editor = editor();
        let id = editor.insert_shape(CoreEaselShapeKind::Circle, point(300., 300.), point(300., 300.), false);
        assert_eq!(editor.selected.as_deref(), Some(id.as_str()));
        editor.set_color(CoreEaselColor::DarkBlue, &id);
        assert!(editor.undo());
        assert_eq!(shape_of(object(&editor.document, &id).unwrap()).unwrap().color, CoreEaselColor::Red);
        assert!(editor.undo());
        assert!(editor.selected.is_none());
        assert_eq!(editor.document.objects.len(), 1);
        assert!(editor.redo());
        assert_eq!(editor.document.objects.len(), 2);
        assert!(!editor.change("Move", |_| {}));
    }

    #[test]
    fn a_duplicated_title_is_ordinary_text() {
        let mut editor = editor();
        let title = crate::easels::title_object(&editor.document).unwrap().id.clone();
        editor.selected = Some(title.clone());
        let copy = editor.duplicate_selection().unwrap();
        let copied = object(&editor.document, &copy).unwrap();
        assert!(!text_of(copied).unwrap().is_title);
        assert_eq!(copied.frame.x, 220.);
        editor.make_title(&copy);
        assert_eq!(crate::easels::title_object(&editor.document).unwrap().id, copy);
    }

    #[test]
    fn empty_text_goes_when_typing_ends() {
        let mut editor = editor();
        let id = editor.insert_text(point(100., 100.), "");
        assert_eq!(object(&editor.document, &id).unwrap().frame.height, 22.);
        editor.commit_text(&id, "  ", &|_, _| 22.);
        assert!(object(&editor.document, &id).is_none());
        let id = editor.insert_text(point(100., 100.), "");
        editor.commit_text(&id, "Hello", &|_, _| 40.);
        assert_eq!(object(&editor.document, &id).unwrap().frame.height, 40.);
        assert!(editor.step_text_style(&id, true, &|_, _| 50.));
        assert_eq!(text_of(object(&editor.document, &id).unwrap()).unwrap().style, CoreEaselTextStyle::H2);
    }

    #[test]
    fn frames_stay_on_the_page() {
        let mut editor = editor();
        let id = editor.insert_shape(CoreEaselShapeKind::Rectangle, point(10., 10.), point(110., 60.), false);
        editor.set_frame(CoreEaselRect { x: -500., y: -20., width: 100., height: 50. }, &id, "Move");
        assert_eq!(
            object(&editor.document, &id).unwrap().frame,
            CoreEaselRect { x: -80., y: 0., width: 100., height: 50. }
        );
    }
}

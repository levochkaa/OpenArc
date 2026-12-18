//! Edits one Easel, as the Mac app's `BrowserEaselEditor`: every change is one undo step, and the view saves the
//! document after each. The geometry comes from the core (`easels::geometry`); text is measured by the view.

use openarc_core::easels::{
    self as core, CoreEaselCapture, CoreEaselColor, CoreEaselContent, CoreEaselDocument, CoreEaselFont, CoreEaselImage,
    CoreEaselLink, CoreEaselObject, CoreEaselPalette, CoreEaselPoint, CoreEaselRect, CoreEaselShape,
    CoreEaselShapeKind, CoreEaselSize, CoreEaselText, CoreEaselTextFormat, CoreEaselTextStyle,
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
        crate::ui::settings::ts(match self {
            Tool::Pointer => "browser.easel.tool.pointer",
            Tool::Image => "browser.easel.tool.image",
            Tool::Text => "browser.easel.tool.text",
            Tool::Circle => "browser.easel.tool.circle",
            Tool::Rectangle => "browser.easel.tool.rectangle",
            Tool::Arrow => "browser.easel.tool.arrow",
            Tool::Freehand => "browser.easel.tool.pen",
        })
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
    /// The selected objects, in the order they were picked.
    selection: Vec<String>,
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

pub fn link_of(object: &CoreEaselObject) -> Option<&CoreEaselLink> {
    match &object.content {
        CoreEaselContent::Link { link } => Some(link),
        _ => None,
    }
}

/// The picture file an object shows.
pub fn file_name(object: &CoreEaselObject) -> Option<&str> {
    match &object.content {
        CoreEaselContent::Image { image } => Some(&image.file_name),
        CoreEaselContent::Capture { capture } => Some(&capture.file_name),
        CoreEaselContent::Link { link } => link.file_name.as_deref(),
        _ => None,
    }
}

/// Points the object's picture at another file, as a pasted copy keeps its own.
pub fn set_file_name(object: &mut CoreEaselObject, name: String) {
    match &mut object.content {
        CoreEaselContent::Image { image } => image.file_name = name,
        CoreEaselContent::Capture { capture } => capture.file_name = name,
        CoreEaselContent::Link { link } => link.file_name = Some(name),
        _ => {}
    }
}

pub fn object<'a>(document: &'a CoreEaselDocument, id: &str) -> Option<&'a CoreEaselObject> {
    document.objects.iter().find(|object| object.id == id)
}

/// Whether two frames overlap or touch, as `CGRect.intersects` has it for a line drawn over the canvas.
fn intersects(a: CoreEaselRect, b: CoreEaselRect) -> bool {
    a.x <= b.max_x() && b.x <= a.max_x() && a.y <= b.max_y() && b.y <= a.max_y()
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
        Self { document, selection: Vec::new(), tool: Tool::Pointer, undo: Vec::new(), redo: Vec::new(), now }
    }

    /// The selected object while only one is; its handles, colors and text keys act on it.
    pub fn selected(&self) -> Option<&str> {
        match self.selection.as_slice() {
            [id] => Some(id),
            _ => None,
        }
    }

    pub fn set_selected(&mut self, id: Option<String>) {
        self.selection = id.into_iter().collect();
    }

    pub fn selection(&self) -> &[String] {
        &self.selection
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selection.iter().any(|selected| selected == id)
    }

    pub fn selected_object(&self) -> Option<&CoreEaselObject> {
        self.selected().and_then(|id| object(&self.document, id))
    }

    /// The selected objects in the document's order.
    pub fn selected_objects(&self) -> Vec<CoreEaselObject> {
        self.document.objects.iter().filter(|object| self.is_selected(&object.id)).cloned().collect()
    }

    /// Selects these objects, the ones the document still has.
    pub fn select(&mut self, ids: Vec<String>) {
        let mut selection: Vec<String> = Vec::new();
        for id in ids {
            if !selection.contains(&id) && object(&self.document, &id).is_some() {
                selection.push(id);
            }
        }
        self.selection = selection;
    }

    /// Adds the object to the selection, or takes it out when it is in.
    pub fn toggle_selection(&mut self, id: &str) {
        if self.is_selected(id) {
            self.selection.retain(|selected| selected != id);
        } else {
            let mut ids = self.selection.clone();
            ids.push(id.to_owned());
            self.select(ids);
        }
    }

    pub fn select_all(&mut self) {
        self.select(self.document.objects.iter().map(|object| object.id.clone()).collect());
    }

    /// The objects a rectangle touches, in the document's order.
    pub fn objects_intersecting(&self, rect: CoreEaselRect) -> Vec<String> {
        self.document
            .objects
            .iter()
            .filter(|object| intersects(object.frame, rect))
            .map(|object| object.id.clone())
            .collect()
    }

    /// Moves every selected object by the offset in one undo step.
    pub fn move_selection(&mut self, dx: f64, dy: f64) {
        if self.selection.is_empty() || (dx == 0. && dy == 0.) {
            return;
        }
        let ids = self.selection.clone();
        self.change("Move", |document| {
            for object in &mut document.objects {
                if ids.contains(&object.id) {
                    object.frame = core::normalized_frame(object.frame.offset(dx, dy));
                }
            }
        });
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

    /// Drops selected objects the document no longer has.
    fn drop_missing_selection(&mut self) {
        if self.selection.iter().any(|id| object(&self.document, id).is_none()) {
            self.select(self.selection.clone());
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
            self.set_selected(Some(id.clone()));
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

    /// A card for a web address, its address the title until the page answers.
    pub fn insert_link(&mut self, url: &str, center: CoreEaselPoint) -> String {
        let link = CoreEaselLink {
            url_string: url.to_owned(),
            title: url.to_owned(),
            summary: None,
            file_name: None,
            video_url_string: None,
            is_live: false,
        };
        self.insert(
            CoreEaselObject {
                id: crate::session::new_id(),
                frame: core::link_frame(center),
                content: CoreEaselContent::Link { link },
            },
            true,
        )
    }

    /// The page of a link card answered: its title, summary and picture join the card in the step that inserted it,
    /// and a first picture makes the card taller. Returns whether the card changed.
    pub fn fill_link(&mut self, link: CoreEaselLink, id: &str) -> bool {
        let Some(index) = index(&self.document, id) else { return false };
        let Some(old) = link_of(&self.document.objects[index]) else { return false };
        if old.url_string != link.url_string || *old == link {
            return false;
        }
        let had_picture = old.file_name.is_some();
        let object = &mut self.document.objects[index];
        object.frame = core::link_filled_frame(object.frame, had_picture, link.file_name.is_some());
        object.content = CoreEaselContent::Link { link };
        true
    }

    /// Shows a link card as its live page or video, or back as the card, its top leading corner kept.
    pub fn set_link_live(&mut self, live: bool, id: &str) {
        self.change("Arrange", |document| {
            let Some(index) = index(document, id) else { return };
            let object = &mut document.objects[index];
            let CoreEaselContent::Link { link } = &mut object.content else { return };
            if link.is_live == live {
                return;
            }
            link.is_live = live;
            object.frame = core::link_live_frame(object.frame, live, link.file_name.is_some());
        });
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
        let ids = std::mem::take(&mut self.selection);
        if ids.is_empty() {
            return;
        }
        self.change("Delete", |document| document.objects.retain(|object| !ids.contains(&object.id)));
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

    /// Typing ends: an empty box goes, unless it is the title; the frame stays as it was, its text shrinking to fit.
    pub fn commit_text(&mut self, id: &str, string: &str, formats: Vec<CoreEaselTextFormat>) {
        let Some(object) = object(&self.document, id) else { return };
        let Some(text) = text_of(object) else { return };
        if string.trim().is_empty() && !text.is_title {
            self.change("Typing", |document| document.objects.retain(|object| object.id != id));
            self.set_selected(None);
        } else if string != text.string || formats != text.formats {
            let mut text = text.clone();
            text.string = string.to_owned();
            text.formats = formats;
            self.update_content(id, "Typing", |content| *content = CoreEaselContent::Text { text });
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

    /// A picture's text description, as the core keeps one; an empty one removes it.
    pub fn set_alt_text(&mut self, typed: &str, id: &str) {
        let alt_text = core::easel_alt_text(typed.to_owned());
        let changes = object(&self.document, id).is_some_and(
            |object| matches!(&object.content, CoreEaselContent::Image { image } if image.alt_text != alt_text),
        );
        if !changes {
            return;
        }
        self.update_content(id, "Text Description", |content| {
            if let CoreEaselContent::Image { image } = content {
                image.alt_text = alt_text;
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
        assert_eq!(editor.selected(), Some(id.as_str()));
        editor.set_color(CoreEaselColor::DarkBlue, &id);
        assert!(editor.undo());
        assert_eq!(shape_of(object(&editor.document, &id).unwrap()).unwrap().color, CoreEaselColor::Red);
        assert!(editor.undo());
        assert!(editor.selected().is_none());
        assert_eq!(editor.document.objects.len(), 1);
        assert!(editor.redo());
        assert_eq!(editor.document.objects.len(), 2);
        assert!(!editor.change("Move", |_| {}));
    }

    #[test]
    fn a_duplicated_title_is_ordinary_text() {
        let mut editor = editor();
        let title = crate::easels::title_object(&editor.document).unwrap().id.clone();
        editor.set_selected(Some(title.clone()));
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
        editor.commit_text(&id, "  ", Vec::new());
        assert!(object(&editor.document, &id).is_none());
        let id = editor.insert_text(point(100., 100.), "");
        editor.commit_text(&id, "Hello", Vec::new());
        // The frame stays as drawn: its text shrinks to fit it.
        assert_eq!(object(&editor.document, &id).unwrap().frame.height, 22.);
        assert!(editor.step_text_style(&id, true, &|_, _| 50.));
        assert_eq!(object(&editor.document, &id).unwrap().frame.height, 50.);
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

    #[test]
    fn several_objects_select_move_and_delete_together() {
        let mut editor = editor();
        let first = editor.insert_shape(CoreEaselShapeKind::Rectangle, point(10., 300.), point(110., 360.), false);
        let second = editor.insert_shape(CoreEaselShapeKind::Circle, point(400., 300.), point(500., 400.), false);
        assert_eq!(editor.objects_intersecting(CoreEaselRect { x: 0., y: 290., width: 420., height: 20. }).len(), 2);
        editor.set_selected(Some(first.clone()));
        editor.toggle_selection(&second);
        assert_eq!(editor.selection(), [first.clone(), second.clone()]);
        assert!(editor.selected().is_none());
        editor.move_selection(5., -10.);
        assert_eq!(object(&editor.document, &first).unwrap().frame.y, 290.);
        assert_eq!(object(&editor.document, &second).unwrap().frame.x, 405.);
        // One step undoes the move of both.
        assert!(editor.undo());
        assert_eq!(object(&editor.document, &second).unwrap().frame.x, 400.);
        editor.toggle_selection(&first);
        assert_eq!(editor.selected(), Some(second.as_str()));
        editor.select_all();
        assert_eq!(editor.selection().len(), 3);
        editor.delete_selection();
        assert!(editor.document.objects.is_empty());
        assert!(editor.undo());
        assert_eq!(editor.document.objects.len(), 3);
    }

    #[test]
    fn a_link_card_fills_in_within_the_step_that_made_it() {
        let mut editor = editor();
        let id = editor.insert_link("https://example.com", point(500., 300.));
        assert_eq!(object(&editor.document, &id).unwrap().frame.height, 96.);
        let mut link = link_of(object(&editor.document, &id).unwrap()).unwrap().clone();
        link.title = "Example".to_owned();
        link.file_name = Some("a.png".to_owned());
        assert!(editor.fill_link(link, &id));
        assert_eq!(object(&editor.document, &id).unwrap().frame.height, 268.);
        editor.set_link_live(true, &id);
        assert_eq!(object(&editor.document, &id).unwrap().frame.width, 480.);
        assert!(editor.undo());
        assert!(editor.undo());
        assert!(object(&editor.document, &id).is_none(), "One undo takes the card and its page's answer");
    }
}

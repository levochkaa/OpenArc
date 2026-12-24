//! The small drawings beside the settings that change how OpenArc looks: a browser window in a few shapes, drawn for
//! each choice, so the choice shows before it is made. No text and no real page is in them.

use gpui::{AnyElement, Div, IntoElement, ParentElement, Rgba, Styled, div, prelude::*, px, svg};

use super::{controls::Colors, registry};
use crate::ui::{
    symbols::{self, Weight},
    theme,
};

/// What a drawing shows. A `bool` is the setting switched on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drawing {
    /// The window in one appearance, or half in each.
    Light,
    Dark,
    Automatic,
    SidebarLeft,
    SidebarRight,
    /// Where the address and the page's buttons are.
    AddressInSidebar,
    PageToolbar,
    WindowToolbar,
    AdaptiveDark(bool),
    Blur(bool),
    BookmarksBar(bool),
    FullUrl(bool),
    FocusRing(bool),
    FolderPreview(bool),
    RecentPages(bool),
    MailPreview(bool),
    Meetings(bool),
    PictureInPicture(bool),
    SmallWindow(bool),
    Peek(bool),
    ChatButton(bool),
}

/// The drawing's own height; its width follows the shape it fills.
const HEIGHT: f32 = 100.;
const SIDEBAR: f32 = 44.;
const MARGIN: f32 = 6.;

fn rgb(value: u32) -> Rgba {
    gpui::rgb(value)
}

#[derive(Clone, Copy)]
struct Palette {
    chrome: Rgba,
    line: Rgba,
    page: Rgba,
    page_line: Rgba,
    floating: Rgba,
    floating_edge: Rgba,
}

impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                chrome: rgb(0x34333f),
                line: rgb(0x625f73),
                page: rgb(0x1b1b1f),
                page_line: rgb(0x3f3f47),
                floating: rgb(0x45434f),
                floating_edge: rgb(0x6d6a7d),
            }
        } else {
            Self {
                chrome: rgb(0xdfdceb),
                line: rgb(0xb5b0c8),
                page: rgb(0xffffff),
                page_line: rgb(0xdedee4),
                floating: rgb(0xffffff),
                floating_edge: rgb(0xb5b0c8),
            }
        }
    }
}

/// The color a site paints the top of its page, which the page toolbar takes.
const SITE: u32 = 0x4b8f8c;
const SITE_LINE: u32 = 0xb7d6d4;

/// Shapes laid on a sheet `width` by [`HEIGHT`] units, scaled to the drawing's size.
struct Sheet {
    scale: f32,
    width: f32,
    items: Vec<AnyElement>,
}

impl Sheet {
    fn shape(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Div {
        let s = self.scale;
        div()
            .absolute()
            .left(px(x * s))
            .top(px(y * s))
            .w(px(w.max(0.) * s))
            .h(px(h.max(0.) * s))
            .rounded(px(radius * s))
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        let shape = self.shape(x, y, w, h, radius).bg(color);
        self.items.push(shape.into_any_element());
    }

    fn outlined(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: Rgba, edge: Rgba, line: f32) {
        let shape = self.shape(x, y, w, h, radius).bg(fill).border(px(line)).border_color(edge);
        self.items.push(shape.into_any_element());
    }

    fn symbol(&mut self, name: &str, x: f32, y: f32, side: f32, color: Rgba) {
        let glyph = symbols::symbol(name, side * self.scale, Weight::Semibold);
        let cell = self
            .shape(x, y, side, side, 0.)
            .flex()
            .items_center()
            .justify_center()
            .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).flex_none().text_color(color));
        self.items.push(cell.into_any_element());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Toolbar {
    None,
    Page,
    Window,
}

/// A window's frame: its page's place, once the sidebar and the bars are drawn.
#[derive(Clone, Copy)]
struct Frame {
    x: f32,
    width: f32,
    right: bool,
    toolbar: Toolbar,
    bookmarks: bool,
}

#[derive(Clone, Copy)]
struct Page {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Frame {
    fn whole(sheet: &Sheet) -> Self {
        Self { x: 0., width: sheet.width, right: false, toolbar: Toolbar::None, bookmarks: false }
    }

    fn sidebar_x(&self) -> f32 {
        if self.right { self.x + self.width - SIDEBAR + 2. } else { self.x + MARGIN }
    }

    /// Draws the sidebar, the bars and the page, and answers where the page is.
    fn draw(&self, sheet: &mut Sheet, palette: &Palette, accent: Rgba) -> Page {
        let left = self.sidebar_x();
        let width = SIDEBAR - MARGIN - 2.;
        let mut top = 9.;
        if self.toolbar == Toolbar::None {
            sheet.fill(left, top, width, 9., 3., palette.line);
        }
        top += 16.;
        for (index, share) in [1., 0.72, 0.86].into_iter().enumerate() {
            sheet.fill(left, top + index as f32 * 10., width * share, 5., 2.5, palette.line);
        }
        let x = if self.right { self.x + MARGIN } else { self.x + SIDEBAR + 4. };
        let w = self.width - SIDEBAR - 4. - MARGIN;
        let mut y = MARGIN;
        let pill = if palette.page == rgb(0xffffff) { rgb(0xffffff) } else { palette.floating };
        if self.toolbar == Toolbar::Window {
            for dot in 0..2 {
                sheet.fill(x + dot as f32 * 9., y + 1., 6., 6., 3., palette.line);
            }
            sheet.outlined(x + 21., y - 1., w - 21., 10., 4., pill, accent, 1.);
            y += 13.;
        }
        if self.bookmarks {
            let mut from = x;
            for share in [0.2, 0.28, 0.16] {
                sheet.fill(from, y, 5., 5., 1.5, accent);
                sheet.fill(from + 7., y + 0.5, w * share - 7., 4., 2., palette.line);
                from += w * share + 7.;
            }
            y += 10.;
        }
        let h = HEIGHT - MARGIN - y;
        sheet.fill(x, y, w, h, 5., palette.page);
        if self.toolbar == Toolbar::Page {
            // One color from the bar down through the page's own top.
            sheet.fill(x, y, w, 32., 5., rgb(SITE));
            sheet.fill(x, y + 24., w, 8., 0., rgb(SITE));
            for dot in 0..2 {
                sheet.fill(x + 5. + dot as f32 * 9., y + 4., 6., 6., 3., rgb(SITE_LINE));
            }
            sheet.outlined(x + 26., y + 2.5, w - 31., 9., 4., rgb(0x5f9f9c), accent, 1.);
            sheet.fill(x + 8., y + 20., w * 0.4, 5., 2.5, rgb(SITE_LINE));
        }
        Page { x, y, w, h }
    }
}

fn text_lines(sheet: &mut Sheet, x: f32, y: f32, w: f32, count: usize, color: Rgba) {
    for index in 0..count {
        let share = [1., 0.84, 0.94, 0.6][index % 4];
        sheet.fill(x, y + index as f32 * 9., w * share, 4., 2., color);
    }
}

/// `drawing` filling `width` by `height` points with corners of `radius`, in the window's appearance. Nothing in it may
/// reach a corner: GPUI cuts what a shape holds along straight edges only.
pub(super) fn draw(drawing: Drawing, width: f32, height: f32, radius: f32, colors: &Colors) -> AnyElement {
    let scale = height / HEIGHT;
    let mut sheet = Sheet { scale, width: width / scale, items: Vec::new() };
    let accent = Rgba::from(theme::accent_color());
    let dark = match drawing {
        Drawing::Light => false,
        Drawing::Dark | Drawing::AdaptiveDark(_) => true,
        _ => colors.dark,
    };
    let palette = Palette::new(dark);
    let mut background = palette.chrome;
    let whole = Frame::whole(&sheet);
    match drawing {
        Drawing::Light | Drawing::Dark => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.6, 3, palette.page_line);
        }
        Drawing::Automatic => {
            let half = sheet.width / 2.;
            // Each half has the corners of its side, with nothing of the other's under them.
            background = gpui::rgba(0);
            let light = sheet.shape(0., 0., half + 1., HEIGHT, 0.).rounded_l(px(radius));
            sheet.items.push(light.bg(Palette::new(false).chrome).into_any_element());
            let dark = sheet.shape(half, 0., 0., HEIGHT, 0.).w_auto().right(px(0.)).rounded_r(px(radius));
            sheet.items.push(dark.bg(Palette::new(true).chrome).into_any_element());
            for (index, dark) in [false, true].into_iter().enumerate() {
                let palette = Palette::new(dark);
                let left = index as f32 * half;
                for (line, share) in [1., 0.72, 0.86].into_iter().enumerate() {
                    sheet.fill(left + 7., 11. + line as f32 * 10., 20. * share, 5., 2.5, palette.line);
                }
                sheet.fill(left + 33., MARGIN, half - 39., HEIGHT - 2. * MARGIN, 5., palette.page);
                text_lines(&mut sheet, left + 40., 17., (half - 39.) * 0.6, 3, palette.page_line);
            }
        }
        Drawing::SidebarLeft | Drawing::SidebarRight => {
            let frame = Frame { right: drawing == Drawing::SidebarRight, ..whole };
            let page = frame.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.6, 3, palette.page_line);
            let left = frame.sidebar_x();
            sheet.fill(left, 25., SIDEBAR - MARGIN - 2., 5., 2.5, accent);
        }
        Drawing::AddressInSidebar => {
            let page = whole.draw(&mut sheet, &palette, accent);
            sheet.outlined(MARGIN, 9., SIDEBAR - MARGIN - 2., 10., 4., palette.floating, accent, 1.);
            // The same page as with a toolbar: only the bar is gone.
            sheet.fill(page.x, page.y, page.w, 18., 5., rgb(SITE));
            sheet.fill(page.x, page.y + 10., page.w, 8., 0., rgb(SITE));
            sheet.fill(page.x + 8., page.y + 7., page.w * 0.4, 5., 2.5, rgb(SITE_LINE));
            text_lines(&mut sheet, page.x + 8., page.y + 28., page.w * 0.7, 3, palette.page_line);
        }
        Drawing::PageToolbar => {
            let page = Frame { toolbar: Toolbar::Page, ..whole }.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 8., page.y + 42., page.w * 0.7, 3, palette.page_line);
        }
        Drawing::WindowToolbar => {
            let page = Frame { toolbar: Toolbar::Window, ..whole }.draw(&mut sheet, &palette, accent);
            sheet.fill(page.x, page.y, page.w, 18., 5., rgb(SITE));
            sheet.fill(page.x, page.y + 10., page.w, 8., 0., rgb(SITE));
            sheet.fill(page.x + 8., page.y + 7., page.w * 0.4, 5., 2.5, rgb(SITE_LINE));
            text_lines(&mut sheet, page.x + 8., page.y + 28., page.w * 0.7, 3, palette.page_line);
        }
        Drawing::AdaptiveDark(on) => {
            let page = whole.draw(&mut sheet, &palette, accent);
            let lines = if on { palette.page_line } else { rgb(0xc9c9d1) };
            if !on {
                sheet.fill(page.x, page.y, page.w, page.h, 5., rgb(0xffffff));
            }
            text_lines(&mut sheet, page.x + 9., page.y + 12., page.w * 0.72, 4, lines);
        }
        Drawing::Blur(on) => {
            // A wallpaper behind the window, which its edges let through while the setting is on.
            background = rgb(0x5b7fd6);
            let width = sheet.width;
            sheet.fill(0., 0., width * 0.62, 62., 31., rgb(0xe48fb4));
            sheet.fill(width * 0.42, 44., width * 0.48, 70., 35., rgb(0xf0b36a));
            let chrome = Rgba { a: if on { 0.62 } else { 1. }, ..palette.chrome };
            sheet.fill(10., 10., width - 20., 80., 7., chrome);
            for (index, share) in [1., 0.72, 0.86].into_iter().enumerate() {
                sheet.fill(17., 20. + index as f32 * 10., 32. * share, 5., 2.5, palette.line);
            }
            sheet.fill(55., 16., width - 71., 68., 5., palette.page);
            text_lines(&mut sheet, 63., 27., (width - 71.) * 0.7, 3, palette.page_line);
        }
        Drawing::BookmarksBar(on) => {
            let page = Frame { bookmarks: on, ..whole }.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
        }
        Drawing::FullUrl(on) => {
            let width = sheet.width;
            sheet.outlined(10., 26., width - 20., 28., 9., palette.floating, palette.floating_edge, 1.);
            let site = width * 0.36;
            let site_x = if on { 20. } else { (width - site) / 2. };
            sheet.fill(site_x, 37., site, 7., 3.5, accent);
            if on {
                sheet.fill(site_x + site + 4., 37., width - 30. - site_x - site, 7., 3.5, palette.line);
            }
            sheet.fill(10., 62., width - 20., HEIGHT, 5., palette.page);
        }
        Drawing::FocusRing(on) => {
            let width = sheet.width;
            let pane = (width - 3. * MARGIN) / 2.;
            let edge = if on { accent } else { palette.page };
            sheet.outlined(MARGIN, MARGIN, pane, HEIGHT - 2. * MARGIN, 6., palette.page, edge, 2.);
            sheet.fill(2. * MARGIN + pane, MARGIN, pane, HEIGHT - 2. * MARGIN, 6., palette.page);
            for left in [MARGIN, 2. * MARGIN + pane] {
                text_lines(&mut sheet, left + 10., 20., pane - 24., 4, palette.page_line);
            }
        }
        Drawing::FolderPreview(on) | Drawing::RecentPages(on) | Drawing::MailPreview(on) => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
            let glyph = match drawing {
                Drawing::FolderPreview(_) => "folder.fill",
                Drawing::RecentPages(_) => "doc.text",
                _ => "envelope.fill",
            };
            sheet.fill(4., 41., SIDEBAR - 4., 15., 4., palette.floating);
            sheet.symbol(glyph, 7., 43., 11., accent);
            sheet.fill(22., 46., 13., 5., 2.5, palette.line);
            if on {
                let (x, y, w, h) = (SIDEBAR + 8., 34., sheet.width - SIDEBAR - 34., 54.);
                sheet.outlined(x, y, w, h, 6., palette.floating, palette.floating_edge, 1.);
                for index in 0..3 {
                    let top = y + 8. + index as f32 * 15.;
                    let round = if matches!(drawing, Drawing::MailPreview(_)) { 4. } else { 2. };
                    sheet.fill(x + 7., top, 8., 8., round, accent);
                    sheet.fill(x + 20., top + 1.5, (w - 28.) * [1., 0.7, 0.85][index], 5., 2.5, palette.line);
                }
            }
        }
        Drawing::Meetings(on) => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
            sheet.fill(4., 41., SIDEBAR - 4., if on { 32. } else { 15. }, 4., palette.floating);
            sheet.symbol("calendar", 7., 43., 11., accent);
            sheet.fill(22., 46., 13., 5., 2.5, palette.line);
            if on {
                sheet.fill(8., 59., 2., 9., 1., accent);
                sheet.fill(13., 60., 21., 3., 1.5, palette.line);
                sheet.fill(13., 65., 14., 3., 1.5, palette.line);
            }
        }
        Drawing::PictureInPicture(on) => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 4, palette.page_line);
            if on {
                let (w, h) = (56., 34.);
                let (x, y) = (page.x + page.w - w - 6., page.y + page.h - h - 6.);
                sheet.outlined(x, y, w, h, 5., rgb(0x26262b), palette.floating_edge, 1.);
                sheet.symbol("play.fill", x + w / 2. - 7., y + h / 2. - 7., 14., gpui::rgb(0xffffff));
            }
        }
        Drawing::SmallWindow(on) => {
            let page = whole.draw(&mut sheet, &palette, accent);
            if on {
                text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
                let (w, h) = (page.w * 0.62, 58.);
                let (x, y) = (sheet.width - w - 3., HEIGHT - h - 3.);
                sheet.outlined(x, y, w, h, 6., palette.floating, accent, 1.5);
                sheet.fill(x + 6., y + 14., w - 12., h - 20., 3., palette.page);
                sheet.fill(x + w * 0.3, y + 5., w * 0.4, 4., 2., palette.line);
            } else {
                sheet.fill(MARGIN, 25., SIDEBAR - MARGIN - 2., 5., 2.5, accent);
                text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 4, palette.page_line);
            }
        }
        Drawing::Peek(on) => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.8, 4, palette.page_line);
            if on {
                sheet.fill(page.x, page.y, page.w, page.h, 5., Rgba { r: 0., g: 0., b: 0., a: 0.28 });
                let (x, y, w, h) = (page.x + 12., page.y + 10., page.w - 24., page.h - 20.);
                sheet.outlined(x, y, w, h, 6., palette.floating, accent, 1.5);
                text_lines(&mut sheet, x + 9., y + 12., w * 0.6, 4, palette.line);
            } else {
                sheet.fill(MARGIN, 25., SIDEBAR - MARGIN - 2., 5., 2.5, accent);
            }
        }
        Drawing::ChatButton(on) => {
            let width = sheet.width;
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
            // The address, large enough to show the button at its end.
            sheet.outlined(14., 34., width - 28., 32., 10., palette.floating, palette.floating_edge, 1.);
            sheet.fill(26., 46.5, width * 0.36, 7., 3.5, palette.line);
            if on {
                sheet.symbol("bubble.left.fill", width - 43., 41., 18., accent);
            }
        }
    }
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .rounded(px(radius))
        .bg(background)
        .children(sheet.items)
        .into_any_element()
}

/// One of a few looks to choose from, shown as its drawing over its name.
pub(super) struct Choice {
    pub value: &'static str,
    pub title: String,
    pub detail: Option<String>,
    pub drawing: Drawing,
}

const CHOICE_HEIGHT: f32 = 110.;
const CHOICE_GAP: f32 = 14.;
/// The space around the choices' own column in the pane.
const RING: f32 = 2.;

/// The choices side by side, the chosen one ringed and ticked. Each takes a third of the pane, or half with two.
pub(super) fn choices(
    id: &'static str,
    label: &str,
    options: Vec<Choice>,
    selected: &str,
    colors: &Colors,
    choose: impl Fn(&'static str, &mut gpui::App) + 'static,
) -> AnyElement {
    let count = options.len() as f32;
    let pane = super::controls::PANE_WIDTH - 2. * super::controls::CONTENT_PADDING;
    let width = ((pane - (count - 1.) * CHOICE_GAP) / count).floor();
    let choose = std::rc::Rc::new(choose);
    // `openarc settings` takes the value a card stands for, as it does a pop-up's.
    let values: Vec<&'static str> = options.iter().map(|option| option.value).collect();
    let titles: Vec<String> = options.iter().map(|option| option.title.clone()).collect();
    let pick: registry::Choose = {
        let (values, choose) = (values.clone(), choose.clone());
        std::rc::Rc::new(move |index, _, cx| {
            if let Some(value) = values.get(index) {
                choose(value, cx);
            }
        })
    };
    let position = values.iter().position(|value| *value == selected);
    registry::note_choice(
        &format!("browser.settings.{id}").into(),
        &label.to_owned().into(),
        &titles,
        position,
        true,
        &pick,
    );
    registry::note_values(id, &values.iter().map(|value| (*value).to_owned()).collect::<Vec<_>>());
    let accent = if colors.active { Rgba::from(theme::accent_color()) } else { colors.secondary };
    let cards = options.into_iter().map(|option| {
        let on = option.value == selected;
        let name = gpui::SharedString::from(format!("browser.settings.{id}.{}", option.value));
        let choose = choose.clone();
        let tick = symbols::symbol("checkmark", 8., Weight::Bold);
        let title = super::controls::text(
            option.title.clone(),
            13.,
            gpui::FontWeight::NORMAL,
            if on { colors.label } else { colors.secondary },
        );
        div()
            .id(name.clone())
            .role(gpui::Role::RadioButton)
            .accessibility_id(name)
            .aria_label(gpui::SharedString::from(option.title))
            .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
            .w(px(width))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w_full()
                    .p(px(RING))
                    .rounded(px(12.))
                    .bg(if on { accent } else { colors.card_stroke })
                    .child(draw(option.drawing, width - 2. * RING, CHOICE_HEIGHT, 10., colors)),
            )
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .when(on, |row| {
                        row.child(
                            div().size(px(14.)).rounded_full().bg(accent).flex().items_center().justify_center().child(
                                svg().path(tick.path).w(tick.size.width).h(tick.size.height).text_color(gpui::white()),
                            ),
                        )
                    })
                    .child(title),
            )
            .children(option.detail.map(|detail| {
                div().mt(px(2.)).px(px(6.)).text_center().child(super::controls::text(
                    detail,
                    11.,
                    gpui::FontWeight::NORMAL,
                    colors.secondary,
                ))
            }))
            .on_click(move |_, _, cx| choose(option.value, cx))
    });
    div()
        .id(gpui::SharedString::from(format!("browser.settings.{id}")))
        .role(gpui::Role::RadioGroup)
        .accessibility_id(gpui::SharedString::from(format!("browser.settings.{id}")))
        .aria_label(gpui::SharedString::from(label.to_owned()))
        .flex()
        .flex_row()
        .items_start()
        .gap(px(CHOICE_GAP))
        .children(cards)
        .into_any_element()
}

/// A row for a switch that changes how OpenArc looks: the drawing of its present state, its title and the switch.
pub(super) fn row(
    drawing: Drawing,
    title: String,
    detail: Option<String>,
    control: impl IntoElement,
    colors: &Colors,
) -> AnyElement {
    let picture =
        div().my(px(4.)).rounded(px(8.)).p(px(1.)).bg(colors.card_stroke).child(draw(drawing, 86., 54., 7., colors));
    let label = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(picture)
        .child(div().flex_1().min_w_0().child(super::controls::title_detail(title, detail, colors)));
    super::controls::row(label, control).into_any_element()
}

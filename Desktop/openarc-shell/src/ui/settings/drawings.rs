//! The small drawings beside the settings that change how OpenArc looks: a browser window in a few shapes, drawn for
//! each choice, so the choice shows before it is made. No text and no real page is in them. The welcome draws the same
//! ones in its own colors.

use gpui::{AnyElement, Div, IntoElement, ParentElement, Rgba, Styled, div, prelude::*, px, svg};

use super::{controls::Colors, registry};
use crate::ui::{
    symbols::{self, Weight},
    theme,
};

/// What a drawing shows. A switch's is what it turns on, whatever its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drawing {
    /// The window in one appearance, or half in each.
    Light,
    Dark,
    Automatic,
    SidebarLeft,
    SidebarRight,
    /// Tabs along the window's top.
    TopTabs,
    /// More tabs than fit: narrowed to their icons, or running past the bar's end.
    TabsShrink,
    TabsScroll,
    /// Where the address and the page's buttons are.
    AddressInSidebar,
    PageToolbar,
    WindowToolbar,
    /// The toolbar's choices under tabs along the top.
    TopTabsNoToolbar,
    TopTabsPageToolbar,
    TopTabsWindowToolbar,
    AdaptiveDark,
    Blur,
    BookmarksBar,
    /// The bookmarks bar under tabs along the top.
    TopTabsBookmarksBar,
    FullUrl,
    FocusRing,
    PictureInPicture,
    SmallWindow,
    Peek,
    ChatButton,
    /// The window with everything the welcome lets a person choose.
    Window {
        top: bool,
        right: bool,
        toolbar: Toolbar,
        bookmarks: bool,
    },
    /// What the blocker takes out of pages: gone from the page, or still there.
    Ads {
        blocked: bool,
    },
    Trackers {
        blocked: bool,
    },
    CookieBanners {
        blocked: bool,
    },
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

/// What a drawing is painted with.
pub(crate) struct Paint {
    palette: Palette,
    accent: Rgba,
    dark: bool,
}

impl Paint {
    fn new(colors: &Colors) -> Self {
        Self { palette: Palette::new(colors.dark), accent: theme::accent_color().into(), dark: colors.dark }
    }

    /// The welcome's: the brand's blue on its paper, in either appearance (DESIGN.md).
    pub(crate) fn welcome(blue: Rgba) -> Self {
        let palette = Palette {
            chrome: rgb(0xced1fd),
            line: rgb(0x9095f8),
            page: rgb(0xffffff),
            page_line: rgb(0xd9d6e2),
            floating: rgb(0xffffff),
            floating_edge: rgb(0x9095f8),
        };
        Self { palette, accent: blue, dark: false }
    }
}

/// What the blocker takes out, while it is let through.
const NUISANCE: u32 = 0xf0b36a;
const NUISANCE_LINE: u32 = 0xa86a1f;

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

    /// The empty place of something taken out: a dashed outline with a cross.
    fn taken_out(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, palette: &Palette, accent: Rgba) {
        let place = self.shape(x, y, w, h, radius).border(px(1.)).border_dashed().border_color(palette.line);
        self.items.push(place.into_any_element());
        self.cross(x + w / 2., y + h / 2., accent);
    }

    fn cross(&mut self, x: f32, y: f32, accent: Rgba) {
        self.fill(x - 8.5, y - 8.5, 17., 17., 8.5, accent);
        self.symbol("xmark", x - 5., y - 5., 10., gpui::rgb(0xffffff));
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toolbar {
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

/// A window with its tabs along the top, down to the page under its bars. The accent marks the toolbar's address where
/// the toolbar is the choice (`marks_toolbar`), else the shown tab.
fn tabs_on_top(
    sheet: &mut Sheet,
    toolbar: Toolbar,
    bookmarks: bool,
    marks_toolbar: bool,
    palette: &Palette,
    accent: Rgba,
) -> Page {
    let (x, w) = (MARGIN, sheet.width - 2. * MARGIN);
    let (tab_y, tab_h) = (6., 11.);
    let marks_toolbar = marks_toolbar && toolbar != Toolbar::None;
    let mut from = x + 3.;
    for _ in 0..2 {
        sheet.fill(from, tab_y + 1.5, 8., 8., 2.5, palette.line);
        from += 13.;
    }
    from += 3.;
    let shown = w * 0.24;
    let (tab, title) = if marks_toolbar { (palette.floating, palette.line) } else { (accent, gpui::rgba(0xffffffc0)) };
    sheet.fill(from, tab_y, shown, tab_h, 4., tab);
    sheet.fill(from + 5., tab_y + 4., shown * 0.5, 3., 1.5, title);
    from += shown + 7.;
    let each = (x + w - from) / 3.;
    for index in 0..3 {
        sheet.fill(from + index as f32 * each, tab_y + 3.5, each - 8., 4., 2., palette.line);
    }
    let mut y = 21.;
    if toolbar == Toolbar::Window {
        for dot in 0..2 {
            sheet.fill(x + 3. + dot as f32 * 9., y + 1.5, 6., 6., 3., palette.line);
        }
        let edge = if marks_toolbar { accent } else { palette.floating_edge };
        sheet.outlined(x + 24., y - 0.5, w - 24., 10., 4., palette.floating, edge, 1.);
        y += 13.;
    }
    sheet.fill(x, y, w, HEIGHT - MARGIN - y, 5., palette.page);
    // One color from the toolbar down through the page's own top.
    let color = if toolbar == Toolbar::Page { 32. } else { 18. } + if bookmarks { 9. } else { 0. };
    sheet.fill(x, y, w, color, 5., rgb(SITE));
    sheet.fill(x, y + color - 8., w, 8., 0., rgb(SITE));
    let top = y + color;
    if toolbar == Toolbar::Page {
        for dot in 0..2 {
            sheet.fill(x + 5. + dot as f32 * 9., y + 4., 6., 6., 3., rgb(SITE_LINE));
        }
        let edge = if marks_toolbar { accent } else { rgb(0x5f9f9c) };
        sheet.outlined(x + 26., y + 2.5, w - 31., 9., 4., rgb(0x5f9f9c), edge, 1.);
        y += 14.;
    }
    if bookmarks {
        let mut from = x + 5.;
        for share in [0.2, 0.28, 0.16] {
            sheet.fill(from, y + 2., w * share - 7., 4., 2., rgb(SITE_LINE));
            from += w * share;
        }
        y += 9.;
    }
    sheet.fill(x + 8., y + 6., w * 0.4, 5., 2.5, rgb(SITE_LINE));
    Page { x, y: top, w, h: HEIGHT - MARGIN - top }
}

fn text_lines(sheet: &mut Sheet, x: f32, y: f32, w: f32, count: usize, color: Rgba) {
    for index in 0..count {
        let share = [1., 0.84, 0.94, 0.6][index % 4];
        sheet.fill(x, y + index as f32 * 9., w * share, 4., 2., color);
    }
}

/// A page over the whole drawing, as the blocker's pictures show one.
fn bare_page(sheet: &mut Sheet, palette: &Palette) -> Page {
    let page = Page { x: MARGIN, y: MARGIN, w: sheet.width - 2. * MARGIN, h: HEIGHT - 2. * MARGIN };
    sheet.fill(page.x, page.y, page.w, page.h, 5., palette.page);
    page
}

/// `drawing` filling `width` by `height` points with corners of `radius`, in the window's appearance. Nothing in it may
/// reach a corner: GPUI cuts what a shape holds along straight edges only.
pub(crate) fn draw(drawing: Drawing, width: f32, height: f32, radius: f32, paint: &Paint) -> AnyElement {
    let scale = height / HEIGHT;
    let mut sheet = Sheet { scale, width: width / scale, items: Vec::new() };
    let accent = paint.accent;
    let palette = match drawing {
        Drawing::Light => Palette::new(false),
        Drawing::Dark | Drawing::AdaptiveDark => Palette::new(true),
        _ => paint.palette,
    };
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
        Drawing::TopTabs => {
            let page = tabs_on_top(&mut sheet, Toolbar::Page, false, false, &palette, accent);
            text_lines(&mut sheet, page.x + 8., page.y + 9., page.w * 0.6, 3, palette.page_line);
        }
        Drawing::TabsShrink | Drawing::TabsScroll => {
            // The bar alone, larger, over the top of a page.
            let width = sheet.width;
            let (y, h) = (17., 22.);
            let shown = if drawing == Drawing::TabsShrink { 58. } else { 64. };
            sheet.fill(10., y, shown, h, 7., accent);
            sheet.fill(17., y + 7., 8., 8., 2.5, gpui::rgb(0xffffff));
            sheet.fill(30., y + 9., shown - 30., 4., 2., gpui::rgba(0xffffffc0));
            let mut from = 10. + shown + 6.;
            if drawing == Drawing::TabsShrink {
                while from + 14. <= width - 10. {
                    sheet.fill(from, y + 5., 12., 12., 3.5, palette.line);
                    from += 19.;
                }
            } else {
                let mut faint = [1., 0.75, 0.4, 0.15].into_iter();
                while from < width {
                    let alpha = faint.next().unwrap_or(0.15);
                    let color = Rgba { a: alpha, ..palette.line };
                    sheet.fill(from, y + 5., 12., 12., 3.5, color);
                    sheet.fill(from + 17., y + 9., 30., 4., 2., color);
                    from += 60.;
                }
            }
            sheet.fill(MARGIN, 52., width - 2. * MARGIN, HEIGHT - 52. - MARGIN, 5., palette.page);
            text_lines(&mut sheet, MARGIN + 9., 64., (width - 2. * MARGIN) * 0.6, 3, palette.page_line);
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
        Drawing::TopTabsNoToolbar | Drawing::TopTabsPageToolbar | Drawing::TopTabsWindowToolbar => {
            let toolbar = match drawing {
                Drawing::TopTabsNoToolbar => Toolbar::None,
                Drawing::TopTabsPageToolbar => Toolbar::Page,
                _ => Toolbar::Window,
            };
            let page = tabs_on_top(&mut sheet, toolbar, false, true, &palette, accent);
            text_lines(&mut sheet, page.x + 8., page.y + 9., page.w * 0.6, 3, palette.page_line);
        }
        Drawing::AdaptiveDark => {
            // One page, light as its site has it and dark as the setting makes it.
            let page = whole.draw(&mut sheet, &palette, accent);
            let half = page.w / 2.;
            sheet.fill(page.x, page.y, half, page.h, 5., rgb(0xffffff));
            sheet.fill(page.x + half - 6., page.y, 6., page.h, 0., rgb(0xffffff));
            text_lines(&mut sheet, page.x + 8., page.y + 12., half - 16., 4, rgb(0xc9c9d1));
            text_lines(&mut sheet, page.x + half + 8., page.y + 12., half - 16., 4, palette.line);
        }
        Drawing::Blur => {
            // A wallpaper behind the window, which its edges let through.
            background = rgb(0x5b7fd6);
            let width = sheet.width;
            sheet.fill(0., 0., width * 0.62, 62., 31., rgb(0xe48fb4));
            sheet.fill(width * 0.42, 44., width * 0.48, 70., 35., rgb(0xf0b36a));
            let chrome = Rgba { a: 0.62, ..palette.chrome };
            sheet.fill(10., 10., width - 20., 80., 7., chrome);
            for (index, share) in [1., 0.72, 0.86].into_iter().enumerate() {
                sheet.fill(17., 20. + index as f32 * 10., 32. * share, 5., 2.5, palette.line);
            }
            sheet.fill(55., 16., width - 71., 68., 5., palette.page);
            text_lines(&mut sheet, 63., 27., (width - 71.) * 0.7, 3, palette.page_line);
        }
        Drawing::BookmarksBar => {
            let page = Frame { bookmarks: true, ..whole }.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
        }
        Drawing::TopTabsBookmarksBar => {
            let page = tabs_on_top(&mut sheet, Toolbar::None, true, false, &palette, accent);
            text_lines(&mut sheet, page.x + 8., page.y + 9., page.w * 0.6, 3, palette.page_line);
        }
        Drawing::FullUrl => {
            let width = sheet.width;
            sheet.outlined(10., 26., width - 20., 28., 9., palette.floating, palette.floating_edge, 1.);
            let site = width * 0.36;
            sheet.fill(20., 37., site, 7., 3.5, accent);
            sheet.fill(24. + site, 37., width - 50. - site, 7., 3.5, palette.line);
            sheet.fill(10., 62., width - 20., HEIGHT, 5., palette.page);
        }
        Drawing::FocusRing => {
            let width = sheet.width;
            let pane = (width - 3. * MARGIN) / 2.;
            sheet.outlined(MARGIN, MARGIN, pane, HEIGHT - 2. * MARGIN, 6., palette.page, accent, 2.);
            sheet.fill(2. * MARGIN + pane, MARGIN, pane, HEIGHT - 2. * MARGIN, 6., palette.page);
            for left in [MARGIN, 2. * MARGIN + pane] {
                text_lines(&mut sheet, left + 10., 20., pane - 24., 4, palette.page_line);
            }
        }
        Drawing::PictureInPicture => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 4, palette.page_line);
            let (w, h) = (56., 34.);
            let (x, y) = (page.x + page.w - w - 6., page.y + page.h - h - 6.);
            sheet.outlined(x, y, w, h, 5., rgb(0x26262b), palette.floating_edge, 1.);
            sheet.symbol("play.fill", x + w / 2. - 7., y + h / 2. - 7., 14., gpui::rgb(0xffffff));
        }
        Drawing::SmallWindow => {
            // The desktop with the small window alone in its top right corner: no sidebar, the address and Open in
            // over the page.
            background = rgb(if paint.dark { 0x43577d } else { 0xa3b7dd });
            let (x, y) = (24., 9.);
            let (w, h) = (sheet.width - x - 9., 76.);
            sheet.fill(x, y, w, h, 7., palette.chrome);
            let mut from = x + 6.;
            if cfg!(target_os = "macos") {
                for color in [0xff5f57, 0xfebc2e, 0x28c840] {
                    sheet.fill(from, y + 6., 5., 5., 2.5, rgb(color));
                    from += 8.;
                }
                from += 3.;
            }
            let open_in = 24.;
            let end = x + w - 5. - open_in;
            sheet.outlined(from, y + 4., end - 4. - from, 9., 4., palette.floating, palette.floating_edge, 1.);
            sheet.fill(end, y + 4., open_in, 9., 4., accent);
            sheet.fill(x, y + 17., w, h - 17., 7., palette.page);
            sheet.fill(x, y + 17., w, 16., 0., rgb(SITE));
            sheet.fill(x + 9., y + 23., w * 0.36, 5., 2.5, rgb(SITE_LINE));
            text_lines(&mut sheet, x + 9., y + 42., w * 0.7, 3, palette.page_line);
        }
        Drawing::Peek => {
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.8, 4, palette.page_line);
            sheet.fill(page.x, page.y, page.w, page.h, 5., Rgba { r: 0., g: 0., b: 0., a: 0.28 });
            let (x, y, w, h) = (page.x + 12., page.y + 10., page.w - 24., page.h - 20.);
            sheet.outlined(x, y, w, h, 6., palette.floating, accent, 1.5);
            text_lines(&mut sheet, x + 9., y + 12., w * 0.6, 4, palette.line);
        }
        Drawing::ChatButton => {
            let width = sheet.width;
            let page = whole.draw(&mut sheet, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 11., page.w * 0.7, 3, palette.page_line);
            // The address, large enough to show the button at its end.
            sheet.outlined(14., 34., width - 28., 32., 10., palette.floating, palette.floating_edge, 1.);
            sheet.fill(26., 46.5, width * 0.36, 7., 3.5, palette.line);
            sheet.symbol("bubble.left.fill", width - 43., 41., 18., accent);
        }
        Drawing::Window { top: true, toolbar, bookmarks, .. } => {
            let page = tabs_on_top(&mut sheet, toolbar, bookmarks, false, &palette, accent);
            text_lines(&mut sheet, page.x + 9., page.y + 9., page.w * 0.6, 3, palette.page_line);
        }
        Drawing::Window { right, toolbar, bookmarks, .. } => {
            let frame = Frame { right, toolbar, bookmarks, ..whole };
            let page = frame.draw(&mut sheet, &palette, accent);
            let top = if toolbar == Toolbar::Page { 42. } else { 12. };
            text_lines(&mut sheet, page.x + 9., page.y + top, page.w * 0.6, 3, palette.page_line);
            sheet.fill(frame.sidebar_x(), 25., SIDEBAR - MARGIN - 2., 5., 2.5, accent);
        }
        Drawing::Ads { blocked } => {
            let page = bare_page(&mut sheet, &palette);
            let inner = page.w - 16.;
            let side = inner * 0.34;
            let places =
                [(page.x + 8., page.y + 8., inner, 24.), (page.x + 8. + inner - side, page.y + 40., side, 40.)];
            for (x, y, w, h) in places {
                if blocked {
                    sheet.taken_out(x, y, w, h, 4., &palette, accent);
                } else {
                    sheet.fill(x, y, w, h, 4., rgb(NUISANCE));
                    sheet.fill(x + 7., y + 7., w * 0.45, 5., 2.5, rgb(NUISANCE_LINE));
                    let button = (w * 0.22).max(18.);
                    sheet.fill(x + w - 7. - button, y + h - 13., button, 7., 3.5, rgb(0xffffff));
                }
            }
            text_lines(&mut sheet, page.x + 8., page.y + 42., inner - side - 12., 4, palette.page_line);
        }
        Drawing::Trackers { blocked } => {
            // The page asks three other sites for something that knows the person.
            let width = sheet.width;
            let page = Page { x: MARGIN + 4., y: 14., w: width * 0.4, h: HEIGHT - 28. };
            let (wall, eye) = (width * 0.62, 22.);
            let trackers = width - MARGIN - 6. - eye;
            for row in 0..3 {
                let y = 21. + row as f32 * 29.;
                let from = page.x + page.w;
                if blocked {
                    sheet.fill(from, y - 1., wall - from, 2., 1., palette.line);
                    let place = sheet
                        .shape(trackers, y - 11., eye, eye, 11.)
                        .border(px(1.))
                        .border_dashed()
                        .border_color(palette.line);
                    sheet.items.push(place.into_any_element());
                    sheet.symbol("eye", trackers + 4., y - 7., 14., palette.line);
                } else {
                    sheet.fill(from, y - 1., trackers - from, 2., 1., rgb(NUISANCE_LINE));
                    sheet.fill(trackers, y - 11., eye, eye, 11., rgb(NUISANCE));
                    sheet.symbol("eye", trackers + 4., y - 7., 14., rgb(0x5c3608));
                }
            }
            if blocked {
                sheet.fill(wall - 1.5, 10., 3., HEIGHT - 20., 1.5, accent);
                for row in 0..3 {
                    sheet.cross(wall, 21. + row as f32 * 29., accent);
                }
            }
            sheet.fill(page.x, page.y, page.w, page.h, 5., palette.page);
            text_lines(&mut sheet, page.x + 9., page.y + 14., page.w - 18., 5, palette.page_line);
        }
        Drawing::CookieBanners { blocked } => {
            let page = bare_page(&mut sheet, &palette);
            text_lines(&mut sheet, page.x + 8., page.y + 10., page.w * 0.7, 3, palette.page_line);
            let (x, y, w, h) = (page.x + 8., page.y + 42., page.w - 16., 38.);
            if blocked {
                sheet.taken_out(x, y, w, h, 6., &palette, accent);
            } else {
                sheet.fill(x, y, w, h, 6., rgb(NUISANCE));
                // The cookie, with its chips.
                sheet.fill(x + 9., y + 8., 22., 22., 11., rgb(NUISANCE_LINE));
                for (left, top) in [(15., 13.), (22., 17.), (16., 22.)] {
                    sheet.fill(x + left, y + top, 4., 4., 2., rgb(0xffffff));
                }
                let buttons = (w * 0.3).min(50.);
                sheet.fill(x + 39., y + 12., w - 39. - buttons - 18., 5., 2.5, rgb(NUISANCE_LINE));
                sheet.fill(x + 39., y + 21., (w - 39. - buttons - 18.) * 0.7, 5., 2.5, rgb(NUISANCE_LINE));
                sheet.fill(x + w - buttons - 8., y + 8., buttons, 9., 4.5, rgb(0xffffff));
                sheet.fill(x + w - buttons - 8., y + 21., buttons, 9., 4.5, rgb(0xffffff));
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
    let paint = Paint::new(colors);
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
                    .child(draw(option.drawing, width - 2. * RING, CHOICE_HEIGHT, 10., &paint)),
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

/// A row for a switch that changes how OpenArc looks: the drawing of what it turns on, its title and the switch.
pub(super) fn row(
    drawing: Drawing,
    title: String,
    detail: Option<String>,
    control: impl IntoElement,
    colors: &Colors,
) -> AnyElement {
    let picture = div().my(px(4.)).rounded(px(8.)).p(px(1.)).bg(colors.card_stroke).child(draw(
        drawing,
        86.,
        54.,
        7.,
        &Paint::new(colors),
    ));
    let label = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(picture)
        .child(div().flex_1().min_w_0().child(super::controls::title_detail(title, detail, colors)));
    super::controls::row(label, control).into_any_element()
}

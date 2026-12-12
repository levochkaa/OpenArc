//! An Easel as a web page that runs no script: every object is placed in Easel points and scaled with the page's
//! width through container query units, so the drawing keeps its shape in any browser, light or dark. The apps write
//! it when they export an Easel; the server serves the same page for an Easel's shared link.

use std::fmt::Write;

use super::{CARD_RADIUS, STROKE_WIDTH, TEXT_INSET, WIDTH, arrow_head, color_rgb, font_metrics};

/// The fonts Hip, Fancy and Mono are set in, which an export carries in its `fonts` folder.
pub const FONT_FILES: [&str; 4] = ["Inter.ttf", "EBGaramond.ttf", "SpaceMono-Regular.ttf", "SpaceMono-Bold.ttf"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Formatting over part of a text, in UTF-16 code units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Format {
    pub location: u32,
    pub length: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text {
        string: String,
        /// `ultra`, `h0`, `h1`, `h2` or `body`.
        style: String,
        /// `clean`, `hip`, `fancy` or `mono`.
        font: String,
        formats: Vec<Format>,
    },
    Shape {
        /// `rectangle`, `circle`, `arrow` or `freehand`.
        kind: String,
        color: String,
        /// A drawing's points, each from 0 to 1 within the frame.
        points: Vec<(f64, f64)>,
        arrow_start: (f64, f64),
        arrow_end: (f64, f64),
    },
    /// `src` is where the page finds the picture, `None` when it was not kept.
    Image {
        src: Option<String>,
        alt: Option<String>,
    },
    Capture {
        src: Option<String>,
        url: String,
        title: String,
    },
    Link {
        url: String,
        title: String,
        summary: Option<String>,
        src: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub frame: Rect,
    pub content: Content,
}

/// An Easel ready to draw: its palette (`vibrant` or `chill`) and its objects, back to front.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: String,
    pub palette: String,
    pub objects: Vec<Object>,
}

/// What surrounds the drawing in a whole document.
pub struct Options<'a> {
    /// Where the page finds [`FONT_FILES`], ending in `/`; `None` sets the text in the system's faces.
    pub fonts: Option<&'a str>,
    pub lang: &'a str,
    /// Markup before and after the drawing, already escaped.
    pub header: &'a str,
    pub footer: &'a str,
    /// Markup added to the head, already escaped.
    pub head: &'a str,
}

pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// An address a link may open: http, https or mailto, with no spaces or control characters.
pub fn safe_href(url: &str) -> Option<&str> {
    let url = url.trim();
    let scheme = url.split_once(':')?.0.to_ascii_lowercase();
    let allowed = matches!(scheme.as_str(), "http" | "https" | "mailto");
    (allowed && !url.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(url)
}

/// The site an address belongs to, without `www.`.
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.split(':').next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_ascii_lowercase()
}

/// How far down the drawing goes: 40 points past its last object, 300 at least.
pub fn height(objects: &[Object]) -> f64 {
    let bottom = objects.iter().map(|object| object.frame.y + object.frame.height).fold(0., f64::max);
    (bottom + 40.).max(300.)
}

fn number(value: f64) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let rounded = (value * 100.).round() / 100.;
    let text = format!("{rounded:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

/// The page's own rules: the drawing's frame, its objects, and the faces when `fonts` names where they are.
pub fn style(fonts: Option<&str>) -> String {
    let mut css = String::new();
    if let Some(base) = fonts {
        let base = escape(base);
        let _ = write!(
            css,
            "@font-face{{font-family:\"OpenArc Inter\";src:url(\"{base}Inter.ttf\") format(\"truetype\");font-weight:100 900}}\
             @font-face{{font-family:\"OpenArc EB Garamond\";src:url(\"{base}EBGaramond.ttf\") format(\"truetype\");font-weight:400 800}}\
             @font-face{{font-family:\"OpenArc Space Mono\";src:url(\"{base}SpaceMono-Regular.ttf\") format(\"truetype\");font-weight:400}}\
             @font-face{{font-family:\"OpenArc Space Mono\";src:url(\"{base}SpaceMono-Bold.ttf\") format(\"truetype\");font-weight:700}}\n"
        );
    }
    css.push_str(&STYLE.replace("@WIDTH", &number(WIDTH)).replace("@INSET", &number(TEXT_INSET)));
    css
}

/// The palette's colors as the drawing's variables, black and white swapped in dark mode.
pub fn palette_style(palette: &str) -> String {
    let palette = if palette == "chill" { "chill" } else { "vibrant" };
    let variables = |dark: bool| {
        super::COLORS
            .iter()
            .map(|color| format!("--easel-{color}:{};", hex(color_rgb(palette, color, dark).unwrap_or(0))))
            .collect::<String>()
    };
    format!(".easel{{{}}}\n@media (prefers-color-scheme: dark){{.easel{{{}}}}}\n", variables(false), variables(true))
}

const STYLE: &str = r#"
.easel-frame { container-type: inline-size; width: 100%; }
.easel {
  --u: calc(100cqw / @WIDTH);
  --easel-background: #FEFDFE;
  --easel-card: #FFFFFF;
  --easel-border: rgba(0, 0, 0, 0.1);
  --easel-secondary: rgba(0, 0, 0, 0.5);
  --easel-faint: rgba(0, 0, 0, 0.1);
  --easel-link: #0068DA;
  position: relative;
  width: 100%;
  height: calc(var(--height) * var(--u));
  background: var(--easel-background);
  color: var(--easel-black);
  overflow: hidden;
}
@media (prefers-color-scheme: dark) {
  .easel {
    --easel-background: #0E0E0F;
    --easel-card: #292929;
    --easel-border: #696969;
    --easel-secondary: rgba(255, 255, 255, 0.55);
    --easel-faint: rgba(255, 255, 255, 0.1);
    --easel-link: #419CFF;
  }
}
.easel > * {
  position: absolute;
  box-sizing: border-box;
  margin: 0;
  left: calc(var(--x) * var(--u));
  top: calc(var(--y) * var(--u));
  width: calc(var(--w) * var(--u));
  height: calc(var(--h) * var(--u));
}
.easel .text {
  padding: 0 calc(@INSET * var(--u));
  font-size: calc(var(--size) * var(--u));
  line-height: var(--line);
  font-weight: var(--weight);
  white-space: pre-wrap;
  overflow-wrap: break-word;
  overflow: visible;
  text-align: center;
}
.easel .text.body { text-align: left; }
.easel .text a { color: var(--easel-link); text-decoration: underline; }
.easel .clean { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, Roboto, sans-serif; }
.easel .hip { font-family: "OpenArc Inter", Inter, -apple-system, BlinkMacSystemFont, system-ui, sans-serif; }
.easel .fancy { font-family: "OpenArc EB Garamond", "EB Garamond", "New York", Georgia, serif; }
.easel .mono { font-family: "OpenArc Space Mono", "Space Mono", ui-monospace, Menlo, Consolas, monospace; }
.easel svg { overflow: visible; }
.easel img { display: block; width: 100%; height: 100%; object-fit: cover; }
.easel .picture { background: var(--easel-faint); }
.easel .picture.missing, .easel .capture.missing {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: calc(8 * var(--u));
  color: var(--easel-secondary);
  font: calc(12 * var(--u)) / 1.3 -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
  text-align: center;
}
.easel .capture, .easel .card {
  display: block;
  overflow: hidden;
  border-radius: calc(var(--radius) * var(--u));
  color: inherit;
  text-decoration: none;
}
.easel .capture::after, .easel .card::after {
  content: "";
  position: absolute;
  inset: 0;
  border-radius: inherit;
  box-shadow: inset 0 0 0 1px var(--easel-border);
  pointer-events: none;
}
.easel .capture { background: var(--easel-faint); }
.easel .card {
  background: var(--easel-card);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, Roboto, sans-serif;
}
.easel .card img { height: calc(var(--picture) * var(--u)); }
.easel .card .words { display: block; padding: calc(10 * var(--u)) calc(12 * var(--u)) 0; }
.easel .card .words > span {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  overflow: hidden;
  margin-bottom: calc(3 * var(--u));
}
.easel .card .site { -webkit-line-clamp: 1; font-size: calc(11 * var(--u)); font-weight: 500; color: var(--easel-secondary); }
.easel .card .title { -webkit-line-clamp: 2; font-size: calc(14 * var(--u)); font-weight: 600; line-height: 1.25; }
.easel .card .summary { -webkit-line-clamp: 3; font-size: calc(12 * var(--u)); line-height: 1.3; color: var(--easel-secondary); }
.easel a:focus-visible { outline: 2px solid var(--easel-link); outline-offset: 2px; }
"#;

/// Which formats cover each part of `string`, cut where any starts or ends: the parts in order with their looks.
fn runs<'a>(string: &'a str, formats: &[Format]) -> Vec<(&'a str, Format)> {
    // UTF-16 offset to byte offset, at every character boundary.
    let mut boundaries: Vec<(u32, usize)> = Vec::with_capacity(string.len() + 1);
    let mut units = 0u32;
    for (byte, character) in string.char_indices() {
        boundaries.push((units, byte));
        units += character.len_utf16() as u32;
    }
    boundaries.push((units, string.len()));
    let byte_at = |unit: u32| {
        let index = boundaries.partition_point(|(offset, _)| *offset < unit.min(units));
        boundaries.get(index).map_or(string.len(), |(_, byte)| *byte)
    };
    let mut cuts: Vec<u32> = vec![0, units];
    for format in formats {
        cuts.push(format.location.min(units));
        cuts.push(format.location.saturating_add(format.length).min(units));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut runs = Vec::new();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let (from, to) = (byte_at(start), byte_at(end));
        if from >= to {
            continue;
        }
        let mut look = Format::default();
        for format in formats {
            let (format_start, format_end) = (format.location, format.location.saturating_add(format.length));
            if format_start <= start && end <= format_end {
                look.bold |= format.bold;
                look.italic |= format.italic;
                look.underline |= format.underline;
                look.strikethrough |= format.strikethrough;
                if format.link.is_some() {
                    look.link.clone_from(&format.link);
                }
            }
        }
        runs.push((&string[from..to], look));
    }
    runs
}

fn text_html(string: &str, formats: &[Format]) -> String {
    let mut html = String::new();
    for (part, look) in runs(string, formats) {
        let mut open = String::new();
        let mut close = String::new();
        if let Some(href) = look.link.as_deref().and_then(safe_href) {
            let _ = write!(open, "<a href=\"{}\" rel=\"nofollow noopener ugc\">", escape(href));
            close.insert_str(0, "</a>");
        }
        for (on, tag) in [(look.bold, "b"), (look.italic, "i"), (look.underline, "u"), (look.strikethrough, "s")] {
            if on {
                let _ = write!(open, "<{tag}>");
                close.insert_str(0, &format!("</{tag}>"));
            }
        }
        html.push_str(&open);
        html.push_str(&escape(part));
        html.push_str(&close);
    }
    html
}

fn place(frame: &Rect) -> String {
    format!(
        "--x:{};--y:{};--w:{};--h:{}",
        number(frame.x),
        number(frame.y),
        number(frame.width.max(0.)),
        number(frame.height.max(0.))
    )
}

fn shape_svg(
    frame: &Rect,
    kind: &str,
    color: &str,
    points: &[(f64, f64)],
    start: (f64, f64),
    end: (f64, f64),
) -> String {
    let color_name = if super::COLORS.contains(&color) { color } else { "black" };
    let paint = format!("var(--easel-{color_name})");
    let stroke = if color_name == "white" { "var(--easel-faint)".to_owned() } else { paint.clone() };
    let at = |unit: (f64, f64)| (frame.x + unit.0 * frame.width, frame.y + unit.1 * frame.height);
    let line = format!(
        "stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        number(STROKE_WIDTH)
    );
    let body = match kind {
        "rectangle" => format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{paint}\" fill-opacity=\"0.75\" {line}/>",
            number(frame.x),
            number(frame.y),
            number(frame.width),
            number(frame.height)
        ),
        "circle" => format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{paint}\" fill-opacity=\"0.75\" {line}/>",
            number(frame.x + frame.width / 2.),
            number(frame.y + frame.height / 2.),
            number(frame.width / 2.),
            number(frame.height / 2.)
        ),
        "arrow" => {
            let (from, to) = (at(start), at(end));
            let head = arrow_head(from, to, 1.);
            let path = format!(
                "M{} {}L{} {}M{} {}L{} {}M{} {}L{} {}",
                number(from.0),
                number(from.1),
                number(to.0),
                number(to.1),
                number(head[0].0),
                number(head[0].1),
                number(to.0),
                number(to.1),
                number(head[1].0),
                number(head[1].1),
                number(to.0),
                number(to.1)
            );
            format!("<path d=\"{path}\" fill=\"none\" {line}/>")
        }
        _ => {
            let list: Vec<String> = points
                .iter()
                .map(|unit| {
                    let (x, y) = at(*unit);
                    format!("{},{}", number(x), number(y))
                })
                .collect();
            if list.is_empty() {
                return String::new();
            }
            format!("<polyline points=\"{}\" fill=\"none\" {line}/>", list.join(" "))
        }
    };
    format!(
        "<svg class=\"shape\" style=\"{}\" viewBox=\"{} {} {} {}\" preserveAspectRatio=\"none\" aria-hidden=\"true\">{body}</svg>",
        place(frame),
        number(frame.x),
        number(frame.y),
        number(frame.width.max(0.01)),
        number(frame.height.max(0.01))
    )
}

fn picture(src: Option<&str>, alt: &str) -> String {
    match src {
        Some(src) => {
            format!("<img src=\"{}\" alt=\"{}\" loading=\"lazy\" decoding=\"async\">", escape(src), escape(alt))
        }
        None => String::new(),
    }
}

fn object_html(object: &Object) -> String {
    let frame = &object.frame;
    match &object.content {
        Content::Text { string, style, font, formats } => {
            if string.is_empty() {
                return String::new();
            }
            let font = if font_metrics(font, "body").is_some() { font.as_str() } else { "clean" };
            let metrics = font_metrics(font, style).unwrap_or_else(|| font_metrics(font, "body").unwrap_or_default());
            let class = if style == "body" { format!("text body {font}") } else { format!("text {font}") };
            format!(
                "<div class=\"{class}\" style=\"{};--size:{};--weight:{};--line:{}\">{}</div>",
                place(frame),
                number(metrics.size),
                metrics.weight,
                number(metrics.line_height),
                text_html(string, formats)
            )
        }
        Content::Shape { kind, color, points, arrow_start, arrow_end } => {
            shape_svg(frame, kind, color, points, *arrow_start, *arrow_end)
        }
        Content::Image { src, alt } => {
            let alt = alt.as_deref().unwrap_or_default();
            if src.is_none() {
                return format!("<div class=\"picture missing\" style=\"{}\">{}</div>", place(frame), escape(alt));
            }
            format!("<figure class=\"picture\" style=\"{}\">{}</figure>", place(frame), picture(src.as_deref(), alt))
        }
        Content::Capture { src, url, title } => {
            let inner = if src.is_some() { picture(src.as_deref(), title) } else { escape(title) };
            let missing = if src.is_some() { "" } else { " missing" };
            let style = format!("{};--radius:{}", place(frame), number(CARD_RADIUS));
            match safe_href(url) {
                Some(href) => format!(
                    "<a class=\"capture{missing}\" style=\"{style}\" href=\"{}\" rel=\"nofollow noopener ugc\">{inner}</a>",
                    escape(href)
                ),
                None => format!("<div class=\"capture{missing}\" style=\"{style}\">{inner}</div>"),
            }
        }
        Content::Link { url, title, summary, src } => {
            let picture_height =
                if src.is_some() { (frame.width * 9. / 16.).min((frame.height - 88.).max(0.)) } else { 0. };
            let mut words = format!("<span class=\"site\">{}</span>", escape(&host(url)));
            if !title.is_empty() {
                let _ = write!(words, "<span class=\"title\">{}</span>", escape(title));
            }
            if let Some(summary) = summary.as_deref().filter(|summary| !summary.is_empty()) {
                let _ = write!(words, "<span class=\"summary\">{}</span>", escape(summary));
            }
            let style =
                format!("{};--radius:{};--picture:{}", place(frame), number(CARD_RADIUS), number(picture_height));
            let inner = format!("{}<span class=\"words\">{words}</span>", picture(src.as_deref(), ""));
            match safe_href(url) {
                Some(href) => format!(
                    "<a class=\"card\" style=\"{style}\" href=\"{}\" rel=\"nofollow noopener ugc\">{inner}</a>",
                    escape(href)
                ),
                None => format!("<div class=\"card\" style=\"{style}\">{inner}</div>"),
            }
        }
    }
}

/// The drawing alone, for a page that brings the rules of [`style`] and [`palette_style`].
pub fn canvas(page: &Page) -> String {
    let mut html = format!(
        "<div class=\"easel-frame\"><div class=\"easel\" role=\"group\" aria-label=\"{}\" style=\"--height:{}\">\n",
        escape(&page.title),
        number(height(&page.objects))
    );
    for object in &page.objects {
        let markup = object_html(object);
        if !markup.is_empty() {
            html.push_str(&markup);
            html.push('\n');
        }
    }
    html.push_str("</div></div>");
    html
}

const DOCUMENT_STYLE: &str = r#"
:root { color-scheme: light dark; }
* { box-sizing: border-box; }
body {
  margin: 0;
  background: #FEFDFE;
  color: #1B1D3A;
  font: 14px/1.45 -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, Roboto, sans-serif;
}
@media (prefers-color-scheme: dark) { body { background: #0E0E0F; color: rgba(255, 255, 255, 0.8); } }
main { max-width: 1200px; margin: 0 auto; }
.page-header, .page-footer { max-width: 1200px; margin: 0 auto; padding: 16px 20px; }
.page-footer { color: rgba(0, 0, 0, 0.5); font-size: 13px; }
@media (prefers-color-scheme: dark) { .page-footer { color: rgba(255, 255, 255, 0.55); } }
.page-header a, .page-footer a { color: inherit; }
"#;

/// The Easel as a whole web page.
pub fn document(page: &Page, options: &Options) -> String {
    let mut html = String::new();
    let _ = write!(
        html,
        "<!doctype html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n{}\
         <style>{}{}{}</style>\n</head>\n<body>\n{}<main>\n{}\n</main>\n{}</body>\n</html>\n",
        escape(options.lang),
        escape(&page.title),
        options.head,
        DOCUMENT_STYLE,
        style(options.fonts),
        palette_style(&page.palette),
        options.header,
        canvas(page),
        options.footer
    );
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(string: &str, formats: Vec<Format>) -> Object {
        Object {
            frame: Rect { x: 200., y: 35., width: 600., height: 72. },
            content: Content::Text { string: string.into(), style: "h2".into(), font: "hip".into(), formats },
        }
    }

    #[test]
    fn text_keeps_its_formats_by_utf16_ranges_and_only_safe_links() {
        let formats = vec![
            Format { location: 0, length: 2, bold: true, ..Format::default() },
            Format { location: 3, length: 4, link: Some("https://example.com/?a=1&b=2".into()), ..Format::default() },
            Format { location: 8, length: 2, link: Some("javascript:alert(1)".into()), ..Format::default() },
        ];
        // "😀" takes two UTF-16 units.
        let html = text_html("😀 <ab> x\"y", &formats);
        assert_eq!(
            html,
            "<b>😀</b> <a href=\"https://example.com/?a=1&amp;b=2\" rel=\"nofollow noopener ugc\">&lt;ab&gt;</a> x&quot;y"
        );
    }

    #[test]
    fn a_page_places_every_object_in_easel_points() {
        let page = Page {
            title: "Trip <plans>".into(),
            palette: "chill".into(),
            objects: vec![
                text("Trip", vec![]),
                Object {
                    frame: Rect { x: 10., y: 120., width: 100., height: 50. },
                    content: Content::Shape {
                        kind: "arrow".into(),
                        color: "lightBlue".into(),
                        points: vec![],
                        arrow_start: (0., 0.),
                        arrow_end: (1., 1.),
                    },
                },
                Object {
                    frame: Rect { x: 0., y: 200., width: 300., height: 200. },
                    content: Content::Image { src: Some("images/a b.png".into()), alt: Some("A \"barn\"".into()) },
                },
                Object {
                    frame: Rect { x: 400., y: 200., width: 300., height: 300. },
                    content: Content::Link {
                        url: "https://www.example.com/post".into(),
                        title: "Post".into(),
                        summary: Some("Words".into()),
                        src: Some("images/card.png".into()),
                    },
                },
            ],
        };
        let html = document(&page, &Options { fonts: Some("fonts/"), lang: "en", header: "", footer: "", head: "" });
        assert!(html.contains("<title>Trip &lt;plans&gt;</title>"));
        assert!(html.contains("--height:540"));
        assert!(
            html.contains(
                "class=\"text hip\" style=\"--x:200;--y:35;--w:600;--h:72;--size:21;--weight:700;--line:1.28\""
            )
        );
        assert!(html.contains("stroke=\"var(--easel-lightBlue)\""));
        assert!(html.contains("<img src=\"images/a b.png\" alt=\"A &quot;barn&quot;\""));
        assert!(html.contains("<span class=\"site\">example.com</span>"));
        assert!(html.contains("--picture:168.75"));
        assert!(html.contains("--easel-darkGreen:#1D5914;"));
        assert!(html.contains("url(\"fonts/Inter.ttf\")"));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn addresses_are_checked_and_named_by_their_site() {
        assert_eq!(safe_href(" HTTPS://a.example/x "), Some("HTTPS://a.example/x"));
        assert_eq!(safe_href("data:text/html,x"), None);
        assert_eq!(safe_href("https://a.example/x y"), None);
        assert_eq!(host("https://user@www.Example.com:8080/a?b"), "example.com");
        assert_eq!(number(168.749), "168.75");
        assert_eq!(number(-0.001), "0");
    }
}

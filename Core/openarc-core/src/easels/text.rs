//! An Easel's text and link cards, the same on every platform: lists started and continued as they are typed, the
//! formats over parts of a text as it is edited and formatted, and a pasted web address with its card's frames.
//! Offsets count UTF-16 code units, as the document keeps its formats.

use super::{CoreEaselPoint, CoreEaselRect, CoreEaselTextFormat};
use crate::web::components::UrlComponents;

/// The marker a bulleted line starts with.
pub const BULLET: &str = "• ";
/// A link card's size with its page's picture, and without one.
pub const LINK_CARD_SIZE: (f64, f64) = (320., 268.);
pub const LINK_CARD_SIZE_WITHOUT_PICTURE: (f64, f64) = (320., 96.);
/// A live card's size: its page or video under the bar.
pub const LINK_LIVE_SIZE: (f64, f64) = (480., 340.);
/// The bar over a live card's page, which moves it: its site and title.
pub const LINK_LIVE_BAR_HEIGHT: f64 = 26.;

/// What typing turns into: `text` in place of `length` units at `location`, and the caret after it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreEaselTextEdit {
    pub location: u32,
    pub length: u32,
    pub text: String,
    pub caret: u32,
}

/// A format the keys turn on and off over a selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselTextFormatKind {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

fn utf16_len(string: &str) -> u32 {
    string.encode_utf16().count() as u32
}

fn is_line_break(unit: u16) -> bool {
    matches!(unit, 0x0A | 0x0D | 0x2028 | 0x2029)
}

/// Lists while typing: "- " or "* " at a line's start becomes a bullet; Return continues a bulleted or numbered
/// ("1. ") line with the next item, and Return on an empty item ends the list. `typed` goes over `length` units at
/// `location`; `None` lets the typing through.
#[uniffi::export(name = "core_easel_list_edit")]
pub fn list_edit(string: String, location: u32, length: u32, typed: String) -> Option<CoreEaselTextEdit> {
    let units: Vec<u16> = string.encode_utf16().collect();
    let location_index = location as usize;
    if location_index > units.len() {
        return None;
    }
    let line_start = units[..location_index].iter().rposition(|unit| is_line_break(*unit)).map_or(0, |index| index + 1);
    let before = String::from_utf16_lossy(&units[line_start..location_index]);
    let line_start = line_start as u32;
    let before_length = utf16_len(&before);
    if typed == " " && (before == "-" || before == "*") {
        return Some(CoreEaselTextEdit {
            location: line_start,
            length: before_length,
            text: BULLET.to_owned(),
            caret: line_start + utf16_len(BULLET),
        });
    }
    if typed != "\n" || length != 0 {
        return None;
    }
    let (item, next) = if let Some(item) = before.strip_prefix(BULLET) {
        (item, BULLET.to_owned())
    } else {
        let digits = before.chars().take_while(char::is_ascii_digit).count();
        let item = before[digits..].strip_prefix(". ").filter(|_| (1..=3).contains(&digits))?;
        let number: u32 = before[..digits].parse().ok()?;
        (item, format!("{}. ", number + 1))
    };
    if item.trim_matches([' ', '\t']).is_empty() {
        return Some(CoreEaselTextEdit {
            location: line_start,
            length: before_length,
            text: String::new(),
            caret: line_start,
        });
    }
    let text = format!("\n{next}");
    let caret = location + utf16_len(&text);
    Some(CoreEaselTextEdit { location, length: 0, text, caret })
}

// MARK: - Formats

/// One unit's look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Look {
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    link: Option<String>,
}

impl Look {
    fn of(format: &CoreEaselTextFormat) -> Self {
        Self {
            bold: format.bold,
            italic: format.italic,
            underline: format.underline,
            strikethrough: format.strikethrough,
            link: format.link.clone(),
        }
    }

    fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    fn flag(&mut self, kind: CoreEaselTextFormatKind) -> &mut bool {
        match kind {
            CoreEaselTextFormatKind::Bold => &mut self.bold,
            CoreEaselTextFormatKind::Italic => &mut self.italic,
            CoreEaselTextFormatKind::Underline => &mut self.underline,
            CoreEaselTextFormatKind::Strikethrough => &mut self.strikethrough,
        }
    }
}

/// Each unit's look, for a text `length` units long.
fn looks(formats: &[CoreEaselTextFormat], length: u32) -> Vec<Look> {
    let mut looks = vec![Look::default(); length as usize];
    for format in formats {
        let start = (format.location as usize).min(looks.len());
        let end = (format.location as usize + format.length as usize).min(looks.len());
        for look in &mut looks[start..end] {
            *look = Look::of(format);
        }
    }
    looks
}

/// The runs that are not plain; neighbours that look alike join.
fn formats_of(looks: &[Look]) -> Vec<CoreEaselTextFormat> {
    let mut formats: Vec<CoreEaselTextFormat> = Vec::new();
    for (index, look) in looks.iter().enumerate() {
        if look.is_plain() {
            continue;
        }
        if let Some(last) = formats.last_mut()
            && (last.location + last.length) as usize == index
            && Look::of(last) == *look
        {
            last.length += 1;
            continue;
        }
        formats.push(CoreEaselTextFormat {
            location: index as u32,
            length: 1,
            bold: look.bold,
            italic: look.italic,
            underline: look.underline,
            strikethrough: look.strikethrough,
            link: look.link.clone(),
        });
    }
    formats
}

/// The formats after `removed` units at `location` of a text `length` long gave way to `inserted` new ones. New text
/// looks like the text before it (the first replaced unit, or at the start the first unit), without its link.
#[uniffi::export(name = "core_easel_formats_after_edit")]
pub fn formats_after_edit(
    formats: Vec<CoreEaselTextFormat>,
    length: u32,
    location: u32,
    removed: u32,
    inserted: u32,
) -> Vec<CoreEaselTextFormat> {
    if formats.is_empty() {
        return formats;
    }
    let mut looks = looks(&formats, length);
    let start = (location as usize).min(looks.len());
    let end = (start + removed as usize).min(looks.len());
    let source = if end > start {
        Some(start)
    } else if start > 0 {
        Some(start - 1)
    } else {
        (!looks.is_empty()).then_some(0)
    };
    let mut typed = source.map(|index| looks[index].clone()).unwrap_or_default();
    typed.link = None;
    looks.splice(start..end, std::iter::repeat_n(typed, inserted as usize));
    formats_of(&looks)
}

/// Whether every unit of the range has the format.
#[uniffi::export(name = "core_easel_format_is_on")]
pub fn format_is_on(
    formats: Vec<CoreEaselTextFormat>,
    length: u32,
    location: u32,
    range_length: u32,
    kind: CoreEaselTextFormatKind,
) -> bool {
    let mut looks = looks(&formats, length);
    let start = (location as usize).min(looks.len());
    let end = (start + range_length as usize).min(looks.len());
    end > start && looks[start..end].iter_mut().all(|look| *look.flag(kind))
}

/// ⌘B, ⌘I, ⌘U, ⇧⌘X: the format goes on over the range, or off when all of it has it.
#[uniffi::export(name = "core_easel_toggle_format")]
pub fn toggle_format(
    formats: Vec<CoreEaselTextFormat>,
    length: u32,
    location: u32,
    range_length: u32,
    kind: CoreEaselTextFormatKind,
) -> Vec<CoreEaselTextFormat> {
    let on = !format_is_on(formats.clone(), length, location, range_length, kind);
    let mut looks = looks(&formats, length);
    let start = (location as usize).min(looks.len());
    let end = (start + range_length as usize).min(looks.len());
    for look in &mut looks[start..end] {
        *look.flag(kind) = on;
    }
    formats_of(&looks)
}

/// ⌘K: the range links to `link`, or to nothing.
#[uniffi::export(name = "core_easel_set_text_link")]
pub fn set_text_link(
    formats: Vec<CoreEaselTextFormat>,
    length: u32,
    location: u32,
    range_length: u32,
    link: Option<String>,
) -> Vec<CoreEaselTextFormat> {
    let mut looks = looks(&formats, length);
    let start = (location as usize).min(looks.len());
    let end = (start + range_length as usize).min(looks.len());
    for look in &mut looks[start..end] {
        look.link = link.clone();
    }
    formats_of(&looks)
}

/// The link at a unit of the text.
#[uniffi::export(name = "core_easel_text_link_at")]
pub fn text_link_at(formats: Vec<CoreEaselTextFormat>, index: u32) -> Option<String> {
    formats.into_iter().find(|format| format.location <= index && index < format.location + format.length)?.link
}

/// The address typed into ⌘K's field, as the link keeps it: one without a scheme is https.
#[uniffi::export(name = "core_easel_typed_link")]
pub fn typed_link(typed: String) -> Option<String> {
    let address = typed.trim();
    if address.is_empty() {
        return None;
    }
    let has_scheme = UrlComponents::parse(address).is_some_and(|components| components.scheme().is_some());
    Some(if has_scheme { address.to_owned() } else { format!("https://{address}") })
}

// MARK: - Link cards

/// The http or https address `string` holds alone, trimmed; `None` for anything else.
#[uniffi::export(name = "core_easel_link_address")]
pub fn link_address(string: String) -> Option<String> {
    let trimmed = string.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let components = UrlComponents::parse(trimmed)?;
    let scheme = components.scheme()?.to_ascii_lowercase();
    let has_host = components.host().is_some_and(|host| !host.is_empty());
    (matches!(scheme.as_str(), "http" | "https") && has_host).then(|| trimmed.to_owned())
}

/// The site a card names under its title: the address's host without "www.", or the address itself.
#[uniffi::export(name = "core_easel_link_host")]
pub fn link_host(url_string: String) -> String {
    let host =
        UrlComponents::parse(&url_string).and_then(|components| components.host()).filter(|host| !host.is_empty());
    match host {
        Some(host) => host.strip_prefix("www.").map(str::to_owned).unwrap_or(host),
        None => url_string,
    }
}

/// A new card, centered on `center`, without a picture until its page answers.
#[uniffi::export(name = "core_easel_link_frame")]
pub fn link_frame(center: CoreEaselPoint) -> CoreEaselRect {
    let (width, height) = LINK_CARD_SIZE_WITHOUT_PICTURE;
    CoreEaselRect { x: center.x - width / 2., y: center.y - height / 2., width, height }
}

/// A card's frame once its page answered: a first picture makes it taller, its width kept.
#[uniffi::export(name = "core_easel_link_filled_frame")]
pub fn link_filled_frame(frame: CoreEaselRect, had_picture: bool, has_picture: bool) -> CoreEaselRect {
    if had_picture || !has_picture {
        return frame;
    }
    let height = (frame.width * LINK_CARD_SIZE.1 / LINK_CARD_SIZE.0).round();
    CoreEaselRect { height, ..frame }
}

/// A card shown as its live page or video, or back as the card, its top leading corner kept: a live one is at
/// least 480 wide.
#[uniffi::export(name = "core_easel_link_live_frame")]
pub fn link_live_frame(frame: CoreEaselRect, is_live: bool, has_picture: bool) -> CoreEaselRect {
    let (width, height) = if is_live {
        let width = frame.width.max(LINK_LIVE_SIZE.0);
        (width, (width * LINK_LIVE_SIZE.1 / LINK_LIVE_SIZE.0).round())
    } else if has_picture {
        LINK_CARD_SIZE
    } else {
        LINK_CARD_SIZE_WITHOUT_PICTURE
    };
    CoreEaselRect { width, height, ..frame }
}

/// The bar over a live card's page.
#[uniffi::export(name = "core_easel_link_live_bar_height")]
pub fn link_live_bar_height() -> f64 {
    LINK_LIVE_BAR_HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(typed: &str, at: u32, string: &str) -> Option<(String, u32)> {
        let edit = list_edit(string.to_owned(), at, 0, typed.to_owned())?;
        let mut units: Vec<u16> = string.encode_utf16().collect();
        let range = edit.location as usize..(edit.location + edit.length) as usize;
        units.splice(range, edit.text.encode_utf16());
        Some((String::from_utf16(&units).unwrap(), edit.caret))
    }

    #[test]
    fn lists_start_and_continue_as_they_are_typed() {
        assert_eq!(apply(" ", 6, "Pack\n-").unwrap().0, "Pack\n• ");
        assert_eq!(apply(" ", 1, "*").unwrap(), ("• ".to_owned(), 2));
        assert_eq!(apply(" ", 2, "a-"), None, "Only at a line's start");
        assert_eq!(apply("\n", 7, "• boots").unwrap(), ("• boots\n• ".to_owned(), 10));
        assert_eq!(apply("\n", 8, "1. boots").unwrap().0, "1. boots\n2. ");
        assert_eq!(apply("\n", 10, "• boots\n• ").unwrap(), ("• boots\n".to_owned(), 8));
        assert_eq!(apply("\n", 12, "1. boots\n2. ").unwrap().0, "1. boots\n");
        assert_eq!(apply("\n", 5, "plain"), None);
        assert_eq!(apply("\n", 9, "1234. abc"), None, "Up to three digits");
        assert_eq!(list_edit("• a".to_owned(), 3, 1, "\n".to_owned()), None, "Return over a selection");
        // An emoji counts two units.
        assert_eq!(apply("\n", 4, "• 😀").unwrap(), ("• 😀\n• ".to_owned(), 7));
    }

    fn format(location: u32, length: u32) -> CoreEaselTextFormat {
        CoreEaselTextFormat {
            location,
            length,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            link: None,
        }
    }

    #[test]
    fn formats_toggle_over_a_selection_and_follow_edits() {
        // "Hello world": bold over "Hello", then over all of it, then off.
        let bold = toggle_format(Vec::new(), 11, 0, 5, CoreEaselTextFormatKind::Bold);
        assert_eq!(bold, vec![CoreEaselTextFormat { bold: true, ..format(0, 5) }]);
        assert!(!format_is_on(bold.clone(), 11, 0, 11, CoreEaselTextFormatKind::Bold));
        let all = toggle_format(bold.clone(), 11, 0, 11, CoreEaselTextFormatKind::Bold);
        assert_eq!(all, vec![CoreEaselTextFormat { bold: true, ..format(0, 11) }]);
        assert!(toggle_format(all, 11, 0, 11, CoreEaselTextFormatKind::Bold).is_empty());
        // Typing after a bold word goes on bold; before it, at the start, too; a removed word takes its format.
        assert_eq!(
            formats_after_edit(bold.clone(), 11, 5, 0, 1),
            vec![CoreEaselTextFormat { bold: true, ..format(0, 6) }]
        );
        assert_eq!(
            formats_after_edit(bold.clone(), 11, 0, 0, 2),
            vec![CoreEaselTextFormat { bold: true, ..format(0, 7) }]
        );
        assert_eq!(formats_after_edit(bold.clone(), 11, 6, 0, 3), bold);
        assert!(formats_after_edit(bold, 11, 0, 6, 0).is_empty());
        // A link: the text typed after it is not linked.
        let linked = set_text_link(Vec::new(), 11, 6, 5, Some("https://example.com".to_owned()));
        assert_eq!(text_link_at(linked.clone(), 7).as_deref(), Some("https://example.com"));
        assert_eq!(text_link_at(linked.clone(), 2), None);
        assert_eq!(formats_after_edit(linked.clone(), 11, 11, 0, 1), linked);
        let italic = toggle_format(linked.clone(), 11, 3, 5, CoreEaselTextFormatKind::Italic);
        assert_eq!(italic.len(), 3, "{italic:?}");
        assert!(set_text_link(linked, 11, 0, 11, None).is_empty());
    }

    #[test]
    fn a_web_address_alone_becomes_a_card() {
        assert_eq!(
            link_address(" https://www.example.com/a?b=1 \n".to_owned()).as_deref(),
            Some("https://www.example.com/a?b=1")
        );
        assert_eq!(link_address("ftp://example.com".to_owned()), None);
        assert_eq!(link_address("see https://example.com".to_owned()), None);
        assert_eq!(link_address("example.com".to_owned()), None);
        assert_eq!(link_host("https://www.example.com/a".to_owned()), "example.com");
        assert_eq!(link_host("nothing".to_owned()), "nothing");
        assert_eq!(typed_link(" example.com ".to_owned()).as_deref(), Some("https://example.com"));
        assert_eq!(typed_link("mailto:a@b.c".to_owned()).as_deref(), Some("mailto:a@b.c"));
        assert_eq!(typed_link("  ".to_owned()), None);
        let frame = link_frame(CoreEaselPoint { x: 500., y: 300. });
        assert_eq!(frame, CoreEaselRect { x: 340., y: 252., width: 320., height: 96. });
        assert_eq!(link_filled_frame(frame, false, true).height, 268.);
        assert_eq!(link_filled_frame(frame, true, true), frame);
        let live = link_live_frame(frame, true, false);
        assert_eq!((live.x, live.y, live.width, live.height), (340., 252., 480., 340.));
        assert_eq!(link_live_frame(live, false, true).height, 268.);
    }
}

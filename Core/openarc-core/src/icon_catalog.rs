//! The icons a Space, folder or tab can take in the icon picker: symbols, or any emoji, in the picker's order. Emoji
//! come from Unicode ranges, so new ones need no list.

use icu_properties::{
    CodePointSetData,
    props::{EmojiModifierBase, EmojiPresentation},
};

/// An icon name for an emoji: stored with a prefix, so versions before emoji keep treating it as a plain string.
pub const EMOJI_PREFIX: &str = "emoji:";

/// The symbols of the picker's Icon tab: eight columns of seven rows.
const SYSTEM_IMAGE_NAMES: [&str; 56] = [
    "star.fill",
    "bookmark.fill",
    "heart.fill",
    "flag.fill",
    "bolt.fill",
    "triangle.fill",
    "asterisk",
    "bell.fill",
    "lightbulb.fill",
    "square.on.circle.fill",
    "square.grid.2x2.fill",
    "circle.grid.3x3.fill",
    "square.3.layers.3d",
    "cylinder.split.1x2.fill",
    "tray.2.fill",
    "square.on.square.fill",
    "folder.fill",
    "tray.fill",
    "calendar",
    "envelope.fill",
    "checkmark.square.fill",
    "doc.fill",
    "book.fill",
    "ellipsis.bubble.fill",
    "person.2.fill",
    "terminal.fill",
    "wrench.and.screwdriver.fill",
    "square.fill",
    "oval.portrait.fill",
    "circle.fill",
    "moon.fill",
    "sun.max.fill",
    "globe.americas.fill",
    "leaf.fill",
    "cloud.fill",
    "pawprint.fill",
    "basket.fill",
    "gift.fill",
    "bed.double.fill",
    "fork.knife",
    "dumbbell.fill",
    "airplane",
    "music.note",
    "paintpalette.fill",
    "video.fill",
    "bandage.fill",
    "chevron.left.forwardslash.chevron.right",
    "baseball.fill",
    "cloud",
    "map.fill",
    "flame.fill",
    "takeoutbag.and.cup.and.straw.fill",
    "theatermasks.fill",
    "scroll.fill",
    "hand.thumbsup.fill",
    "tram.fill",
];

const HEARTS_AND_SIGNS: [&str; 55] = [
    "❤️", "🧡", "💛", "💚", "💙", "💜", "🖤", "🤍", "🤎", "💔", "❣️", "💕", "💞", "💓", "💗", "💖", "💘", "💝", "⭐️",
    "✨", "⚡️", "🔥", "💧", "🌈", "☀️", "🌙", "☁️", "❄️", "⛄️", "♻️", "✅", "❌", "❓", "❗️", "⚠️", "🚫", "💯", "🔔",
    "🔕", "🎵", "🎶", "➕", "➖", "➗", "✖️", "♾️", "🔴", "🟠", "🟡", "🟢", "🔵", "🟣", "🟤", "⚫️", "⚪️",
];

const FLAGS: [&str; 5] = ["🏳️", "🏴", "🏁", "🚩", "🏳️‍🌈"];

const COUNTRIES: [&str; 50] = [
    "US", "GB", "DE", "FR", "ES", "IT", "PT", "NL", "BE", "CH", "AT", "SE", "NO", "FI", "DK", "IE", "PL", "CZ", "RO",
    "HU", "GR", "TR", "UA", "RU", "GE", "AM", "AZ", "KZ", "IL", "AE", "SA", "IN", "CN", "JP", "KR", "TH", "VN", "ID",
    "SG", "AU", "NZ", "CA", "MX", "BR", "AR", "CL", "ZA", "EG", "NG", "KE",
];

/// A category of the picker's Emoji tab: the symbol of its button and its emoji.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEmojiCategory {
    pub symbol: String,
    pub emoji: Vec<String>,
}

/// The symbols of the picker's Icon tab, in order.
#[uniffi::export(name = "core_icon_system_image_names")]
pub fn system_image_names() -> Vec<String> {
    SYSTEM_IMAGE_NAMES.iter().map(|name| (*name).to_owned()).collect()
}

/// The emoji of each Emoji tab category, in order.
#[uniffi::export(name = "core_icon_emoji_categories")]
pub fn emoji_categories() -> Vec<CoreEmojiCategory> {
    let category = |symbol: &str, emoji: Vec<String>| CoreEmojiCategory { symbol: symbol.to_owned(), emoji };
    let listed = |list: &[&str]| list.iter().map(|emoji| (*emoji).to_owned()).collect::<Vec<_>>();
    vec![
        category(
            "face.smiling",
            emoji_in(&[
                0x1F600..=0x1F64F,
                0x1F910..=0x1F92F,
                0x1F970..=0x1F97A,
                0x1F9D0..=0x1F9DF,
                0x1F44A..=0x1F450,
                0x1F466..=0x1F487,
                0x1F90C..=0x1F90F,
                0x1F918..=0x1F91F,
                0x1F9B0..=0x1F9B9,
            ]),
        ),
        category("sun.max", emoji_in(&[0x1F400..=0x1F43F, 0x1F980..=0x1F9AE, 0x1F330..=0x1F344, 0x1F300..=0x1F32C])),
        category("cup.and.saucer", emoji_in(&[0x1F345..=0x1F37F, 0x1F950..=0x1F96F, 0x1F9C0..=0x1F9CB])),
        category("medal", emoji_in(&[0x1F380..=0x1F3AF, 0x1F3C0..=0x1F3CF, 0x1F945..=0x1F94F, 0x1F93A..=0x1F93F])),
        category("box.truck", emoji_in(&[0x1F680..=0x1F6FC, 0x1F3D4..=0x1F3F0])),
        category("gift", emoji_in(&[0x1F4A0..=0x1F4FF, 0x1F50A..=0x1F53D, 0x1F9E0..=0x1F9FF, 0x1FA70..=0x1FAFF])),
        category("heart", listed(&HEARTS_AND_SIGNS)),
        category("flag", listed(&FLAGS).into_iter().chain(COUNTRIES.iter().map(|code| flag(code))).collect()),
    ]
}

/// The words a picker search matches an emoji against: the Unicode names of its characters, lowercased, each set
/// off by spaces.
#[uniffi::export(name = "core_icon_emoji_search_name")]
pub fn emoji_search_name(emoji: String) -> String {
    let mut out = String::new();
    for character in emoji.chars() {
        if let Some(name) = unicode_names2::name(character) {
            out.push(' ');
            out.push_str(&name.to_string().to_lowercase());
            out.push(' ');
        }
    }
    out
}

/// The emoji whose names hold `query`, by category, as the picker lists them while searching.
#[uniffi::export(name = "core_icon_emoji_matching")]
pub fn emoji_matching(query: String) -> Vec<CoreEmojiCategory> {
    let query = query.trim().to_lowercase();
    emoji_categories()
        .into_iter()
        .map(|category| CoreEmojiCategory {
            emoji: category
                .emoji
                .into_iter()
                .filter(|emoji| query.is_empty() || emoji_search_name(emoji.clone()).contains(&query))
                .collect(),
            symbol: category.symbol,
        })
        .collect()
}

/// The emoji of an icon name, or `None` for a symbol's.
#[uniffi::export(name = "core_icon_emoji")]
pub fn emoji_of(name: String) -> Option<String> {
    name.strip_prefix(EMOJI_PREFIX).map(str::to_owned)
}

/// The icon name of an emoji.
#[uniffi::export(name = "core_icon_emoji_name")]
pub fn emoji_name(emoji: String) -> String {
    format!("{EMOJI_PREFIX}{emoji}")
}

/// The skin tones the picker offers: none (the emoji's own yellow), then the five Fitzpatrick modifiers.
pub const SKIN_TONE_COUNT: u8 = 6;

/// The emoji in `tone` (0 none, 1 to 5 light to dark) where it takes a skin tone: the modifier goes after its first
/// character, in place of a presentation selector there; others stay as they are.
#[uniffi::export(name = "core_icon_emoji_with_skin_tone")]
pub fn emoji_with_skin_tone(emoji: String, tone: u8) -> String {
    let mut characters = emoji.chars();
    let Some(base) = characters.next() else { return emoji };
    if !(1..SKIN_TONE_COUNT).contains(&tone) || !CodePointSetData::new::<EmojiModifierBase>().contains(base) {
        return emoji;
    }
    let rest = characters.as_str();
    let rest = rest.strip_prefix('\u{FE0F}').unwrap_or(rest);
    let modifier = char::from_u32(0x1F3FB + u32::from(tone - 1)).unwrap_or_default();
    format!("{base}{modifier}{rest}")
}

/// The picker's skin tone choices, in order: a raised hand in each tone.
#[uniffi::export(name = "core_icon_skin_tone_choices")]
pub fn skin_tone_choices() -> Vec<String> {
    (0..SKIN_TONE_COUNT).map(|tone| emoji_with_skin_tone("✋".to_owned(), tone)).collect()
}

fn emoji_in(ranges: &[std::ops::RangeInclusive<u32>]) -> Vec<String> {
    let presentation = CodePointSetData::new::<EmojiPresentation>();
    ranges
        .iter()
        .flat_map(|range| range.clone())
        .filter_map(char::from_u32)
        .filter(|character| presentation.contains(*character))
        .map(String::from)
        .collect()
}

/// The flag of a two-letter region code: its regional indicator letters.
fn flag(code: &str) -> String {
    code.bytes().filter_map(|letter| char::from_u32(0x1F1E6 + u32::from(letter.wrapping_sub(b'A')))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picker_lists_its_symbols_and_emoji() {
        assert_eq!(system_image_names().len(), 56);
        let categories = emoji_categories();
        assert_eq!(categories.len(), 8);
        assert_eq!(categories[0].emoji.first().map(String::as_str), Some("😀"));
        assert!(categories[7].emoji.contains(&"🇺🇸".to_owned()));
        // Text-style symbols in the ranges, such as U+1F321 THERMOMETER, stay out.
        assert!(!categories[1].emoji.contains(&"\u{1F321}".to_owned()));
    }

    #[test]
    fn skin_tones_go_on_emoji_that_take_them() {
        assert_eq!(emoji_with_skin_tone("👍".into(), 3), "👍\u{1F3FD}");
        assert_eq!(emoji_with_skin_tone("👍".into(), 0), "👍");
        // A presentation selector gives way to the modifier; the rest of a sequence stays.
        assert_eq!(emoji_with_skin_tone("☝\u{FE0F}".into(), 1), "☝\u{1F3FB}");
        assert_eq!(emoji_with_skin_tone("🏃\u{200D}♀\u{FE0F}".into(), 5), "🏃\u{1F3FF}\u{200D}♀\u{FE0F}");
        assert_eq!(emoji_with_skin_tone("🐕".into(), 2), "🐕");
        assert_eq!(emoji_with_skin_tone("👍".into(), 9), "👍");
        assert_eq!(emoji_with_skin_tone(String::new(), 2), "");
        let choices = skin_tone_choices();
        assert_eq!(choices.len(), 6);
        assert_eq!(choices[0], "✋");
        assert_eq!(choices[5], "✋\u{1F3FF}");
    }

    #[test]
    fn search_matches_unicode_names() {
        assert!(emoji_search_name("😀".into()).contains("grinning face"));
        let found = emoji_matching("dog".into());
        assert!(found[1].emoji.contains(&"🐕".to_owned()));
        assert!(found[0].emoji.is_empty());
        assert_eq!(emoji_of(emoji_name("🐕".into())).as_deref(), Some("🐕"));
        assert_eq!(emoji_of("star.fill".into()), None);
    }
}

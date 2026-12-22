//! The top toolbar's items. Items are kept by name: the built-in controls, or `command:<id>` for a browser
//! command. Only a flexible space appears twice. Where items sit along the bar is the view's own layout.

use crate::fasthash::FastSet;

const FLEXIBLE_SPACE: &str = "flexibleSpace";
const COMMAND_PREFIX: &str = "command:";
const BUILT_IN: [&str; 9] = [
    "back",
    "forward",
    "reload",
    "copyLink",
    "address",
    FLEXIBLE_SPACE,
    "pinnedExtensions",
    "splitView",
    "siteControls",
];

fn is_known(item: &str, commands: &[String]) -> bool {
    BUILT_IN.contains(&item)
        || item.strip_prefix(COMMAND_PREFIX).is_some_and(|id| commands.iter().any(|known| known == id))
}

fn deduplicated(items: Vec<String>) -> Vec<String> {
    let mut seen = FastSet::default();
    items.into_iter().filter(|item| item == FLEXIBLE_SPACE || seen.insert(item.clone())).collect()
}

/// The toolbar of stored names: names a newer or older version knows are dropped, and only a flexible space
/// stays twice. `commands` are the command IDs this version knows.
#[uniffi::export(name = "core_toolbar_items")]
pub fn toolbar_items(stored: Vec<String>, commands: Vec<String>) -> Vec<String> {
    deduplicated(stored.into_iter().filter(|item| is_known(item, &commands)).collect())
}

/// The toolbar's items, each once but flexible spaces.
#[uniffi::export(name = "core_toolbar_unique")]
pub fn toolbar_unique(items: Vec<String>) -> Vec<String> {
    deduplicated(items)
}

/// Reflect groups with the bar, preserving the order inside adjacent pairs.
/// This conversion works in both directions, including after a drag or removal.
#[uniffi::export(name = "core_toolbar_mirror_pairs")]
pub fn toolbar_mirror_pairs(mut items: Vec<String>) -> Vec<String> {
    for i in 1..items.len() {
        if matches!(
            (items[i - 1].as_str(), items[i].as_str()),
            ("back", "forward") | ("forward", "back") | ("copyLink", "address") | ("address", "copyLink")
        ) {
            items.swap(i - 1, i);
        }
    }
    items
}

/// Palette items not on the toolbar; a flexible space stays available.
#[uniffi::export(name = "core_toolbar_available")]
pub fn toolbar_available(items: Vec<String>, palette: Vec<String>) -> Vec<String> {
    palette.into_iter().filter(|item| item == FLEXIBLE_SPACE || !items.contains(item)).collect()
}

/// The item at `from` moved to `to`, which counts the current items as the drop indicator shows them.
#[uniffi::export(name = "core_toolbar_moving")]
pub fn toolbar_moving(mut items: Vec<String>, from: i64, to: i64) -> Vec<String> {
    let Some(source) = usize::try_from(from).ok().filter(|&source| source < items.len()) else {
        return items;
    };
    let item = items.remove(source);
    let target = if from < to { to - 1 } else { to };
    let index = usize::try_from(target.max(0)).unwrap_or_default().min(items.len());
    items.insert(index, item);
    items
}

/// The item put at `index`; one already there moves instead, but flexible spaces repeat.
#[uniffi::export(name = "core_toolbar_inserting")]
pub fn toolbar_inserting(mut items: Vec<String>, item: String, index: i64) -> Vec<String> {
    if item != FLEXIBLE_SPACE
        && let Some(existing) = items.iter().position(|other| *other == item)
    {
        return toolbar_moving(items, existing as i64, index);
    }
    let index = usize::try_from(index.max(0)).unwrap_or_default().min(items.len());
    items.insert(index, item);
    items
}

#[uniffi::export(name = "core_toolbar_removing")]
pub fn toolbar_removing(mut items: Vec<String>, index: i64) -> Vec<String> {
    if let Some(index) = usize::try_from(index).ok().filter(|&index| index < items.len()) {
        items.remove(index);
    }
    items
}

/// The standard toolbar: navigation, the centered address, actions.
const STANDARD: [&str; 10] = [
    "back",
    "forward",
    "reload",
    FLEXIBLE_SPACE,
    "copyLink",
    "address",
    FLEXIBLE_SPACE,
    "pinnedExtensions",
    "siteControls",
    "splitView",
];

/// The built-in controls with their symbols, in the order the palette shows them.
const BUILT_IN_SYMBOLS: [(&str, &str); 9] = [
    ("back", "arrow.backward"),
    ("forward", "arrow.forward"),
    ("reload", "arrow.clockwise"),
    ("address", "textformat.abc"),
    ("copyLink", "link"),
    (FLEXIBLE_SPACE, "arrow.left.and.right"),
    ("pinnedExtensions", "puzzlepiece.extension"),
    ("splitView", "rectangle.split.2x1"),
    ("siteControls", "slider.horizontal.2.square"),
];

/// The commands that make sense as a button, with their symbols, in the order the palette shows them.
const PALETTE_COMMANDS: [(&str, &str); 41] = [
    ("newTab", "plus"),
    ("toggleSidebar", "sidebar.left"),
    ("toggleBookmark", "star"),
    ("viewDownloads", "arrow.down.circle"),
    ("viewLibrary", "books.vertical"),
    ("openHistory", "clock.arrow.circlepath"),
    ("findInPage", "doc.text.magnifyingglass"),
    ("shareTab", "square.and.arrow.up"),
    ("translatePage", "character.book.closed"),
    ("togglePictureInPicture", "pip"),
    ("captureArea", "crop"),
    ("captureFullPage", "camera.viewfinder"),
    ("capturePortrait", "person.crop.rectangle"),
    ("zoomIn", "plus.magnifyingglass"),
    ("zoomOut", "minus.magnifyingglass"),
    ("resetZoom", "1.magnifyingglass"),
    ("printPage", "printer"),
    ("savePage", "square.and.arrow.down"),
    ("archiveTab", "archivebox"),
    ("togglePinTab", "pin"),
    ("duplicateTab", "plus.square.on.square"),
    ("newLittleWindow", "macwindow.badge.plus"),
    ("newIncognitoWindow", "eye.slash"),
    ("newWindow", "macwindow"),
    ("forceReload", "arrow.clockwise.circle"),
    ("javaScriptConsole", "terminal"),
    ("networkInspector", "network"),
    ("inspectElements", "cursorarrow.rays"),
    ("toggleDeveloperMode", "hammer"),
    ("openExtensions", "puzzlepiece.extension"),
    ("muteAllTabs", "speaker.slash"),
    ("openSettings", "gearshape"),
    ("toggleReader", "doc.plaintext"),
    ("summarizePage", "sparkles.rectangle.stack"),
    ("toggleSiteDarkMode", "moon"),
    ("hideDistractingItems", "eye.slash"),
    ("highlightSelection", "highlighter"),
    ("toggleVideoViewer", "play.rectangle"),
    ("watchPage", "bell.badge"),
    ("describeBoost", "wand.and.stars"),
    ("showMobileTabs", "iphone"),
];

/// The toolbar nothing was changed on.
#[uniffi::export(name = "core_toolbar_standard")]
pub fn toolbar_standard() -> Vec<String> {
    STANDARD.iter().map(|item| (*item).to_owned()).collect()
}

/// Everything the customization palette offers: the built-in controls, then the commands.
#[uniffi::export(name = "core_toolbar_palette")]
pub fn toolbar_palette() -> Vec<String> {
    BUILT_IN_SYMBOLS
        .iter()
        .map(|(item, _)| (*item).to_owned())
        .chain(PALETTE_COMMANDS.iter().map(|(id, _)| format!("{COMMAND_PREFIX}{id}")))
        .collect()
}

/// The symbol a palette item shows, `None` for an item the palette does not offer.
#[uniffi::export(name = "core_toolbar_symbol")]
pub fn toolbar_symbol(item: String) -> Option<String> {
    let symbols = |table: &[(&str, &'static str)], name: &str| {
        table.iter().find(|(known, _)| *known == name).map(|(_, symbol)| (*symbol).to_owned())
    };
    match item.strip_prefix(COMMAND_PREFIX) {
        Some(id) => symbols(&PALETTE_COMMANDS, id),
        None => symbols(&BUILT_IN_SYMBOLS, &item),
    }
}

/// Where an item sits along the bar.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreToolbarSpan {
    pub start: f64,
    pub width: f64,
}

/// Places items along a bar: fixed widths (`Some`) in order, and flexible spaces (`None`) sharing what remains. Two
/// flexible spaces center what stands between them, as far as the items on either side allow.
#[uniffi::export(name = "core_toolbar_spans")]
pub fn toolbar_spans(
    widths: Vec<Option<f64>>,
    spacing: f64,
    padding: f64,
    length: f64,
    flexible_minimum: f64,
) -> Vec<CoreToolbarSpan> {
    let fixed: f64 = widths.iter().flatten().sum();
    let flexible: Vec<usize> = widths.iter().enumerate().filter(|(_, width)| width.is_none()).map(|(i, _)| i).collect();
    let gaps = spacing * widths.len().saturating_sub(1) as f64;
    let free = (length - padding * 2. - fixed - gaps).max(0.);
    let mut flexible_widths = vec![0.; widths.len()];
    if let [first, second] = flexible[..] {
        let before: f64 = widths[..first].iter().flatten().sum();
        let after: f64 = widths[second + 1..].iter().flatten().sum();
        let leading = ((free + after - before) / 2.).max(0.).min(free);
        flexible_widths[first] = leading.max(flexible_minimum);
        flexible_widths[second] = (free - leading).max(flexible_minimum);
    } else {
        for &index in &flexible {
            flexible_widths[index] = (free / flexible.len() as f64).max(flexible_minimum);
        }
    }
    let mut x = padding;
    widths
        .iter()
        .enumerate()
        .map(|(index, width)| {
            let span = CoreToolbarSpan { start: x, width: width.unwrap_or(flexible_widths[index]) };
            x += span.width + spacing;
            span
        })
        .collect()
}

pub const PAGE_BUTTON_WIDTH: f32 = 32.;
pub const PAGE_BUTTON_SPACING: f32 = 5.;
pub const PAGE_TOOLBAR_PADDING: f32 = 5.;

/// Page toolbar geometry. The link sits to the left of the centered title, with an
/// equal reserve on the right. Keep the title between the two banks of buttons
/// when the page is narrow or extensions take the trailing space.
#[uniffi::export(name = "core_page_toolbar_spans")]
pub fn page_toolbar_spans(
    items: Vec<String>,
    length: f64,
    title_width: f64,
    extensions_width: f64,
) -> Vec<CoreToolbarSpan> {
    let widths = items
        .iter()
        .map(|item| match item.as_str() {
            FLEXIBLE_SPACE => None,
            "address" => Some(0.),
            "pinnedExtensions" => Some(extensions_width),
            _ => Some(f64::from(PAGE_BUTTON_WIDTH)),
        })
        .collect::<Vec<_>>();
    let gaps = items
        .windows(2)
        .map(|pair| match (pair[0].as_str(), pair[1].as_str()) {
            ("translation", "siteControls") | ("siteControls", "splitView") => 4.,
            ("copyLink", "address") | ("address", "copyLink") => 3.,
            _ => f64::from(PAGE_BUTTON_SPACING),
        })
        .collect::<Vec<_>>();
    let padding = f64::from(PAGE_TOOLBAR_PADDING);
    let free = (length - 2. * padding - widths.iter().flatten().sum::<f64>() - gaps.iter().sum::<f64>()).max(0.);
    let flexible = widths.iter().filter(|w| w.is_none()).count();
    let title = if !items.iter().any(|item| item == "address") {
        0.
    } else if flexible == 0 {
        free
    } else {
        title_width.ceil().clamp(0., 420.).min(free)
    };
    let space = free - title;
    let mut leading = space / flexible.max(1) as f64;
    if flexible == 2
        && let Some(index) = items.iter().position(|item| item == "address")
        && widths[..index].iter().filter(|w| w.is_none()).count() == 1
    {
        let before = padding + widths[..index].iter().flatten().sum::<f64>() + gaps[..index].iter().sum::<f64>();
        leading = ((length - title) / 2. - before).clamp(0., space);
    }
    let mut x = padding;
    let mut next = leading;
    widths
        .into_iter()
        .enumerate()
        .map(|(i, width)| {
            let width = if items[i] == "address" {
                title
            } else {
                width.unwrap_or_else(|| {
                    let current = next;
                    if flexible == 2 {
                        next = space - leading;
                    }
                    current
                })
            };
            let span = CoreToolbarSpan { start: x, width };
            x += width + gaps.get(i).copied().unwrap_or_default();
            span
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn strings(value: &Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn mirrored_pairs_preserve_direction_and_drag_indices() {
        let saved = toolbar_standard();
        let mut slots = toolbar_mirror_pairs(saved.clone());
        assert_eq!(&slots[..3], ["forward", "back", "reload"]);
        assert_eq!(&slots[4..6], ["address", "copyLink"]);
        let spans = page_toolbar_spans(slots.clone(), 1200., 112., 0.);
        assert_eq!(spans[4].start + spans[4].width + 3., spans[5].start);
        assert_eq!(spans[4].start + spans[4].width / 2., 600.);
        assert_eq!(toolbar_mirror_pairs(slots.clone()), saved);
        slots = toolbar_moving(slots, 1, 3);
        let edited = toolbar_mirror_pairs(slots.clone());
        assert_eq!(&edited[..3], ["forward", "reload", "back"]);
        assert_eq!(toolbar_mirror_pairs(edited), slots);
        assert!(!toolbar_mirror_pairs(toolbar_removing(slots, 5)).iter().any(|item| item == "copyLink"));
    }

    #[test]
    fn page_toolbar_centers_the_title_and_keeps_buttons_in_order() {
        let items: Vec<_> = toolbar_standard().into_iter().filter(|i| i != "pinnedExtensions").collect();
        let spans = page_toolbar_spans(items.clone(), 2322., 112., 0.);
        assert_eq!(
            spans.iter().map(|s| s.start).collect::<Vec<_>>(),
            [5., 42., 79., 116., 1070., 1105., 1222., 2249., 2285.]
        );
        for width in [260., 400., 720., 1600.] {
            let spans = page_toolbar_spans(items.clone(), width, 2500., 0.);
            assert!(spans.windows(2).all(|s| s[0].start + s[0].width <= s[1].start));
            assert_eq!(spans.last().unwrap().start, width - 37.);
            assert!(spans[5].width <= 420.);
        }
    }

    #[test]
    fn page_toolbar_buttons_match_a_pinned_extension_on_either_side() {
        let mut items = toolbar_standard();
        let site = items.iter().position(|i| i == "siteControls").unwrap();
        items.insert(site, "translation".into());
        for order in [items.clone(), toolbar_mirror_pairs(items)] {
            let spans = page_toolbar_spans(order.clone(), 900., 100., 32.);
            for (item, span) in order.iter().zip(&spans) {
                if !matches!(item.as_str(), "address" | FLEXIBLE_SPACE) {
                    assert_eq!(span.width, 32., "{item}");
                }
            }
            assert!(spans.windows(2).all(|pair| pair[0].start + pair[0].width + 3. <= pair[1].start));
        }
    }

    #[test]
    fn translation_has_its_own_slot_and_does_not_move_the_title() {
        let mut items: Vec<_> = toolbar_standard().into_iter().filter(|i| i != "pinnedExtensions").collect();
        let title = items.iter().position(|i| i == "address").unwrap();
        let site = items.iter().position(|i| i == "siteControls").unwrap();
        let before = page_toolbar_spans(items.clone(), 1491., 102., 0.);
        items.insert(site, "translation".into());
        let after = page_toolbar_spans(items.clone(), 1491., 102., 0.);
        assert_eq!(after[title], before[title]);
        assert_eq!(after[site + 1], before[site]);
        assert_eq!(after[site].width, 32.);
        assert_eq!(after[site].start + 36., after[site + 1].start);
        for width in [300., 440., 800.] {
            let spans = page_toolbar_spans(items.clone(), width, 1000., 0.);
            assert!(spans.windows(2).all(|s| s[0].start + s[0].width <= s[1].start));
            assert_eq!(spans.last().unwrap().start, width - 37.);
        }
    }

    #[test]
    fn standard_ends_in_split_but_stored_orders_are_preserved() {
        assert!(toolbar_standard().ends_with(&["siteControls".into(), "splitView".into()]));
        let custom = vec!["splitView".into(), "siteControls".into()];
        assert_eq!(toolbar_items(custom.clone(), vec![]), custom);
    }

    /// The Swift toolbar's items after made-up edits (`tests/fixtures/toolbar-cases.json.gz`).
    #[test]
    fn the_toolbar_matches_the_swift_one() {
        let path = crate::manifest_dir().join("tests/fixtures/toolbar-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let commands = strings(&fixture["commands"]);
        let palette = strings(&fixture["palette"]);
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let mut items = toolbar_items(strings(&case["stored"]), commands.clone());
            let mut steps = vec![json!(items), json!(toolbar_available(items.clone(), palette.clone()))];
            for op in case["ops"].as_array().unwrap() {
                let (a, b) = (op["a"].as_i64().unwrap(), op["b"].as_i64().unwrap());
                items = match op["op"].as_str().unwrap() {
                    "move" => toolbar_moving(items, a, b),
                    "insert" => {
                        let item = op["item"].as_str().unwrap().to_owned();
                        if is_known(&item, &commands) { toolbar_inserting(items, item, b) } else { items }
                    }
                    _ => toolbar_removing(items, a),
                };
                steps.push(json!(items));
            }
            if json!(steps) != want["steps"] {
                failures.push(format!("case {number}: {} != {}", json!(steps), want["steps"]));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(10)].join("\n")
        );
        // The fixture was written before the palette's later commands, which follow its own.
        assert_eq!(toolbar_palette()[..palette.len()], palette[..]);
        assert!(palette.iter().all(|item| toolbar_symbol(item.clone()).is_some()));
        assert_eq!(toolbar_items(toolbar_standard(), commands), toolbar_standard());
    }

    #[test]
    fn two_flexible_spaces_center_what_stands_between_them() {
        let spans = |widths: Vec<Option<f64>>, length: f64, minimum: f64| {
            toolbar_spans(widths, 6., 6., length, minimum)
                .into_iter()
                .map(|span| (span.start, span.width))
                .collect::<Vec<_>>()
        };
        // 28, flexible, 100, flexible, 28 along 400 pt with 6 pt padding and gaps: the address centered at 200.
        assert_eq!(
            spans(vec![Some(28.), None, Some(100.), None, Some(28.)], 400., 0.),
            vec![(6., 28.), (40., 104.), (150., 100.), (256., 104.), (366., 28.)]
        );
        // More on the left than the right: the first space gives way.
        let uneven = spans(vec![Some(28.), Some(28.), Some(28.), None, Some(100.), None, Some(28.)], 400., 0.);
        assert_eq!(uneven[3], (108., 42.));
        assert_eq!(uneven[6], (366., 28.));
        // No room: flexible spaces keep their minimum while customizing.
        assert_eq!(spans(vec![None, Some(400.)], 300., 28.), vec![(6., 28.), (40., 400.)]);
        assert_eq!(spans(vec![], 300., 0.), vec![]);
    }
}

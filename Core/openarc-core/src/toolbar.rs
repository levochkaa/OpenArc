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

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn strings(value: &Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
    }

    /// The Swift toolbar's items after made-up edits (`tests/fixtures/toolbar-cases.json.gz`).
    #[test]
    fn the_toolbar_matches_the_swift_one() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/toolbar-cases.json.gz");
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
    }
}

//! Themes for the browser's own interface: `<config>/themes/NAME.json`, picked by `"theme"` in
//! `<config>/config.json`. A theme recolours the interface's roles per appearance and changes its type, sizes,
//! layout and icons; every key is optional, and what a theme leaves out stays as OpenArc draws it. Values are
//! checked here, so every shell reads the same theme the same way; a bad value is skipped and reported, the rest
//! still applies.
//!
//! ```json
//! {
//!   "dark": { "sidebarRowText": "#ECEFF4", "rowSelected": "rgba(136,192,208,0.3)" },
//!   "light": { "primaryText": "#2E3440" },
//!   "type": { "family": "Avenir Next", "scale": 1.05, "rowSize": 14 },
//!   "metrics": { "rowHeight": 30, "rowSpacing": 2, "rowRadius": 6, "sidebarWidth": 240 },
//!   "layout": { "hide": ["navigationButtons", "profile"], "addressField": "toolbar" },
//!   "icons": { "plus": "plus.circle" }
//! }
//! ```

use serde_json::{Map, Value};

/// Colour roles a theme may set: the interface's own names for its colours.
pub const COLOR_ROLES: &[&str] = &[
    "solidBackground",
    "incognitoBackground",
    "incognitoEmptyPage",
    "commandBarNeutralSelection",
    "internalPageIcon",
    "contentBackground",
    "rowHover",
    "rowSelected",
    "sidebarRowText",
    "sidebarDimText",
    "sidebarFolderStroke",
    "sidebarFolderBack",
    "sidebarFolderFill",
    "sidebarChromeForeground",
    "sidebarChromeDisabledForeground",
    "sidebarChromePressedForeground",
    "sidebarChromeHover",
    "sidebarChromePressed",
    "sidebarDockForeground",
    "splitFocusedPaneBorder",
    "splitFocusedPaneGlow",
    "splitDropTarget",
    "splitChip",
    "splitChipFocused",
    "currentURLRow",
    "currentURLRowHover",
    "currentURLButtonHover",
    "rowCloseHover",
    "rowCloseForeground",
    "sidebarDivider",
    "sidebarOverlayBorder",
    "sidebarTopChromeDivider",
    "sidebarClearButtonForeground",
    "sidebarDropTargetBand",
    "sidebarDropIndicator",
    "primaryText",
    "secondaryText",
    "sidebarPinnedSlash",
    "currentURLText",
    "buttonBackground",
    "buttonHoverBackground",
    "buttonBorder",
    "buttonHoverBorder",
    "buttonDisabledForeground",
    "chromeButtonHoverBackground",
    "chromeButtonPressedBackground",
    "chromeButtonHoverForeground",
    "chromeButtonPressedForeground",
    "chromeButtonHighlightGlow",
    "resizeHandle",
    "resizeHandleHover",
    "commandBarBackdropTint",
    "commandBarPanelTint",
    "commandBarPanelBorder",
    "commandBarFieldTint",
    "commandBarFieldBorder",
    "commandBarPlaceholder",
    "commandBarCompletion",
    "commandBarRowSelectedText",
    "commandBarRowText",
    "commandBarRowDetail",
    "commandBarRowIcon",
    "commandBarSuggestionSelected",
    "incognitoBannerBackground",
    "incognitoBannerBorder",
    "incognitoBannerText",
    "findBarFill",
    "findBarText",
    "findBarPlaceholder",
    "findBarSymbol",
    "findBarControl",
    "findBarControlHover",
    "findBarControlDisabled",
    "findBarDivider",
    "findBarNotFound",
    "tooltipBackground",
    "tooltipBorder",
    "tooltipText",
    "tooltipCaption",
    "tooltipKeyBackground",
    "tooltipKeyBase",
    "tooltipKeyText",
    "librarySectionSelected",
    "librarySectionText",
    "librarySectionSelectedText",
    "librarySectionSelectedIcon",
    "librarySectionSelectedIconFill",
    "libraryRowTitle",
    "libraryRowDetail",
    "libraryCardFill",
    "libraryRowHover",
    "libraryRowTitleHover",
    "libraryRowMore",
    "libraryEaselPanel",
    "libraryEaselPanelEdge",
    "libraryEaselTitle",
    "libraryEaselMark",
    "librarySpaceChip",
    "librarySpaceAvatar",
    "librarySpaceAvatarFace",
    "librarySpaceCardControl",
    "librarySearchIcon",
    "librarySearchPrompt",
    "librarySectionHover",
    "libraryColumnLight",
    "libraryColumnEdge",
];

/// Parts of the sidebar a theme may hide.
pub const HIDEABLE_PARTS: &[&str] = &["navigationButtons", "profile", "spaces", "library"];

const TOP_KEYS: &[&str] = &["$schema", "name", "dark", "light", "type", "metrics", "layout", "icons"];

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreChromeThemeColor {
    pub role: String,
    /// For the dark appearance; else for the light one.
    pub dark: bool,
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreChromeThemeIcon {
    /// The SF Symbol the interface draws.
    pub name: String,
    /// The SF Symbol to draw instead.
    pub replacement: String,
}

/// A theme, read.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreChromeTheme {
    pub name: String,
    pub colors: Vec<CoreChromeThemeColor>,
    pub font_family: Option<String>,
    /// Multiplies every interface text size; 1 when not set.
    pub font_scale: f64,
    /// Sidebar row titles, in points.
    pub row_font_size: Option<f64>,
    pub row_height: Option<f64>,
    pub row_spacing: Option<f64>,
    pub row_radius: Option<f64>,
    pub sidebar_width: Option<f64>,
    pub hidden_parts: Vec<String>,
    /// `sidebar` or `toolbar`.
    pub address_field: Option<String>,
    pub icons: Vec<CoreChromeThemeIcon>,
    /// What was skipped and why.
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreChromeThemeError {
    #[error("{message}")]
    Invalid { message: String },
}

/// `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(r, g, b)` or `rgba(r, g, b, a)`: channels 0 to 255, alpha 0 to 1.
fn parse_color(text: &str) -> Option<[f64; 4]> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let digits: Vec<u8> = hex.bytes().map(|b| (b as char).to_digit(16).unwrap_or(0) as u8).collect();
        return match digits.len() {
            3 => Some([f64::from(digits[0] * 17), f64::from(digits[1] * 17), f64::from(digits[2] * 17), 1.0]),
            6 | 8 => {
                let byte = |i: usize| f64::from(digits[i] * 16 + digits[i + 1]);
                let alpha = if digits.len() == 8 { byte(6) / 255.0 } else { 1.0 };
                Some([byte(0), byte(2), byte(4), alpha])
            }
            _ => None,
        };
    }
    let (body, with_alpha) =
        if let Some(body) = text.strip_prefix("rgba(") { (body, true) } else { (text.strip_prefix("rgb(")?, false) };
    let parts: Vec<&str> = body.strip_suffix(')')?.split(',').map(str::trim).collect();
    if parts.len() != if with_alpha { 4 } else { 3 } {
        return None;
    }
    let mut channels = [0.0, 0.0, 0.0, 1.0];
    for (index, part) in parts.iter().enumerate() {
        if index < 3 {
            let value: u16 = part.parse().ok()?;
            if value > 255 {
                return None;
            }
            channels[index] = f64::from(value);
        } else {
            let value: f64 = part.parse().ok()?;
            if !(0.0..=1.0).contains(&value) {
                return None;
            }
            channels[3] = value;
        }
    }
    Some(channels)
}

struct Reader {
    problems: Vec<String>,
}

impl Reader {
    fn object<'a>(&mut self, value: Option<&'a Value>, key: &str) -> Option<&'a Map<String, Value>> {
        match value? {
            Value::Object(object) => Some(object),
            _ => {
                self.problems.push(format!("{key} isn't an object"));
                None
            }
        }
    }

    fn number(&mut self, block: &Map<String, Value>, path: &str, key: &str, range: (f64, f64)) -> Option<f64> {
        let value = block.get(key)?;
        match value.as_f64() {
            Some(number) if number.is_finite() && number >= range.0 && number <= range.1 => Some(number),
            _ => {
                self.problems.push(format!("{path}.{key} must be a number from {} to {}", range.0, range.1));
                None
            }
        }
    }

    fn unknown_keys(&mut self, block: &Map<String, Value>, path: &str, known: &[&str]) {
        for key in block.keys().filter(|key| !known.contains(&key.as_str())) {
            self.problems.push(format!("{path}{key} isn't a theme key"));
        }
    }
}

fn symbol_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
}

/// Reads a theme file. Only a file that isn't a JSON object fails; anything else wrong is skipped and listed in
/// `problems`.
#[uniffi::export(name = "core_chrome_theme_parse")]
pub fn parse(name: String, json: String) -> Result<CoreChromeTheme, CoreChromeThemeError> {
    let value: Value = serde_json::from_str(&json)
        .map_err(|error| CoreChromeThemeError::Invalid { message: format!("{name}.json isn't JSON: {error}") })?;
    let Value::Object(root) = value else {
        return Err(CoreChromeThemeError::Invalid { message: format!("{name}.json must hold an object") });
    };
    let mut reader = Reader { problems: Vec::new() };
    reader.unknown_keys(&root, "", TOP_KEYS);
    let mut theme = CoreChromeTheme {
        name: root.get("name").and_then(Value::as_str).map_or_else(|| name.clone(), str::to_owned),
        colors: Vec::new(),
        font_family: None,
        font_scale: 1.0,
        row_font_size: None,
        row_height: None,
        row_spacing: None,
        row_radius: None,
        sidebar_width: None,
        hidden_parts: Vec::new(),
        address_field: None,
        icons: Vec::new(),
        problems: Vec::new(),
    };
    for (appearance, dark) in [("light", false), ("dark", true)] {
        let Some(block) = reader.object(root.get(appearance), appearance) else { continue };
        for (role, value) in block {
            if !COLOR_ROLES.contains(&role.as_str()) {
                reader.problems.push(format!("{appearance}.{role} isn't a colour role"));
                continue;
            }
            match value.as_str().and_then(parse_color) {
                Some([red, green, blue, alpha]) => theme.colors.push(CoreChromeThemeColor {
                    role: role.clone(),
                    dark,
                    red: red / 255.0,
                    green: green / 255.0,
                    blue: blue / 255.0,
                    alpha,
                }),
                None => reader
                    .problems
                    .push(format!("{appearance}.{role} isn't a colour (#RGB, #RRGGBB, #RRGGBBAA, rgb() or rgba())")),
            }
        }
    }
    if let Some(block) = reader.object(root.get("type"), "type") {
        reader.unknown_keys(block, "type.", &["family", "scale", "rowSize"]);
        match block.get("family") {
            Some(Value::String(family))
                if !family.trim().is_empty() && family.len() <= 64 && family.trim() == family =>
            {
                theme.font_family = Some(family.clone());
            }
            Some(_) => reader.problems.push("type.family must be a font family name, 1 to 64 characters".to_owned()),
            None => {}
        }
        theme.font_scale = reader.number(block, "type", "scale", (0.85, 1.3)).unwrap_or(1.0);
        theme.row_font_size = reader.number(block, "type", "rowSize", (10.0, 20.0));
    }
    if let Some(block) = reader.object(root.get("metrics"), "metrics") {
        reader.unknown_keys(block, "metrics.", &["rowHeight", "rowSpacing", "rowRadius", "sidebarWidth"]);
        theme.row_height = reader.number(block, "metrics", "rowHeight", (24.0, 56.0));
        theme.row_spacing = reader.number(block, "metrics", "rowSpacing", (0.0, 12.0));
        theme.row_radius = reader.number(block, "metrics", "rowRadius", (0.0, 24.0));
        theme.sidebar_width = reader.number(block, "metrics", "sidebarWidth", (160.0, 400.0));
    }
    if let Some(block) = reader.object(root.get("layout"), "layout") {
        reader.unknown_keys(block, "layout.", &["hide", "addressField"]);
        match block.get("hide") {
            Some(Value::Array(parts)) => {
                for part in parts {
                    match part.as_str() {
                        Some(part) if HIDEABLE_PARTS.contains(&part) => {
                            if !theme.hidden_parts.iter().any(|known| known == part) {
                                theme.hidden_parts.push(part.to_owned());
                            }
                        }
                        _ => reader
                            .problems
                            .push(format!("layout.hide: {part} isn't one of {}", HIDEABLE_PARTS.join(", "))),
                    }
                }
            }
            Some(_) => reader.problems.push("layout.hide must be a list".to_owned()),
            None => {}
        }
        match block.get("addressField").map(|value| value.as_str()) {
            Some(Some(place @ ("sidebar" | "toolbar"))) => theme.address_field = Some(place.to_owned()),
            Some(_) => reader.problems.push("layout.addressField must be \"sidebar\" or \"toolbar\"".to_owned()),
            None => {}
        }
    }
    if let Some(block) = reader.object(root.get("icons"), "icons") {
        for (name, value) in block {
            match value.as_str() {
                Some(replacement) if symbol_name(name) && symbol_name(replacement) => {
                    theme.icons.push(CoreChromeThemeIcon { name: name.clone(), replacement: replacement.to_owned() })
                }
                _ => reader.problems.push(format!("icons.{name} must map an SF Symbol name to another")),
            }
        }
    }
    theme.problems = reader.problems;
    Ok(theme)
}

/// The colour roles a theme may set.
#[uniffi::export(name = "core_chrome_theme_roles")]
pub fn roles() -> Vec<String> {
    COLOR_ROLES.iter().map(|role| (*role).to_owned()).collect()
}

/// The theme `config.json` picks, or `None` for OpenArc's own look (no key, `null`, `""`, or a file that
/// isn't JSON).
#[uniffi::export(name = "core_config_theme_name")]
pub fn config_theme_name(config_json: String) -> Option<String> {
    let value: Value = serde_json::from_str(&config_json).ok()?;
    value.get("theme")?.as_str().map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned)
}

/// `config.json` with `"theme"` set to `name` (removed for `None`) and every other key kept. A file that
/// isn't a JSON object fails, so a person's broken file is never overwritten.
#[uniffi::export(name = "core_config_with_theme")]
pub fn config_with_theme(config_json: String, name: Option<String>) -> Result<String, CoreChromeThemeError> {
    let mut root = if config_json.trim().is_empty() {
        Map::new()
    } else {
        match serde_json::from_str::<Value>(&config_json) {
            Ok(Value::Object(root)) => root,
            _ => {
                return Err(CoreChromeThemeError::Invalid {
                    message: "config.json isn't a JSON object; fix it before choosing a theme".to_owned(),
                });
            }
        }
    };
    match name.filter(|name| !name.trim().is_empty()) {
        Some(name) => {
            root.insert("theme".to_owned(), Value::String(name));
        }
        None => {
            root.remove("theme");
        }
    }
    Ok(serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default() + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_theme() {
        let theme = parse(
            "nord".into(),
            r##"{
              "dark": { "sidebarRowText": "#ECEFF4", "rowSelected": "rgba(136, 192, 208, 0.3)", "nope": "#000", "primaryText": "blue" },
              "light": { "primaryText": "#abc" },
              "type": { "family": "Avenir Next", "scale": 2, "rowSize": 15 },
              "metrics": { "rowHeight": 30, "rowRadius": 6, "sidebarWidth": 1000, "rowSpacing": 2 },
              "layout": { "hide": ["profile", "profile", "dock"], "addressField": "toolbar" },
              "icons": { "plus": "plus.circle", "bad name": "x" },
              "extra": 1
            }"##
                .into(),
        )
        .unwrap();
        assert_eq!(theme.name, "nord");
        let row = theme.colors.iter().find(|c| c.role == "sidebarRowText").unwrap();
        assert!(row.dark && (row.red - 236.0 / 255.0).abs() < 1e-9);
        let selected = theme.colors.iter().find(|c| c.role == "rowSelected").unwrap();
        assert!((selected.alpha - 0.3).abs() < 1e-9);
        let light = theme.colors.iter().find(|c| !c.dark).unwrap();
        assert_eq!((light.red * 255.0).round(), 170.0);
        assert_eq!(theme.colors.len(), 3);
        assert_eq!(theme.font_family.as_deref(), Some("Avenir Next"));
        assert_eq!(theme.font_scale, 1.0);
        assert_eq!(theme.row_font_size, Some(15.0));
        assert_eq!(theme.row_height, Some(30.0));
        assert_eq!(theme.row_radius, Some(6.0));
        assert_eq!(theme.sidebar_width, None);
        assert_eq!(theme.hidden_parts, vec!["profile"]);
        assert_eq!(theme.address_field.as_deref(), Some("toolbar"));
        assert_eq!(theme.icons, vec![CoreChromeThemeIcon { name: "plus".into(), replacement: "plus.circle".into() }]);
        let problems = theme.problems.join("\n");
        for expected in
            ["dark.nope", "dark.primaryText", "type.scale", "metrics.sidebarWidth", "dock", "bad name", "extra"]
        {
            assert!(problems.contains(expected), "{expected} in {problems}");
        }
        assert_eq!(theme.problems.len(), 7);
    }

    #[test]
    fn only_a_non_object_fails() {
        assert!(parse("x".into(), "[1]".into()).is_err());
        assert!(parse("x".into(), "{".into()).is_err());
        assert!(parse("x".into(), "{}".into()).unwrap().problems.is_empty());
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color("#fff"), Some([255.0, 255.0, 255.0, 1.0]));
        assert_eq!(parse_color("#00000080").map(|c| (c[3] * 255.0).round()), Some(128.0));
        assert_eq!(parse_color("rgb(1, 2, 3)"), Some([1.0, 2.0, 3.0, 1.0]));
        assert_eq!(parse_color("rgba(1,2,3,0.5)"), Some([1.0, 2.0, 3.0, 0.5]));
        for bad in ["#ff", "#ggg", "rgb(256,0,0)", "rgba(1,2,3,2)", "rgb(1,2)", "red"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
        assert_eq!(COLOR_ROLES.len(), 106);
    }

    #[test]
    fn config_keeps_other_keys() {
        assert_eq!(config_theme_name(r#"{"theme": "nord", "x": 1}"#.into()).as_deref(), Some("nord"));
        assert_eq!(config_theme_name(r#"{"theme": ""}"#.into()), None);
        assert_eq!(config_theme_name("oops".into()), None);
        let written = config_with_theme(r#"{"x": 1}"#.into(), Some("nord".into())).unwrap();
        assert_eq!(config_theme_name(written.clone()).as_deref(), Some("nord"));
        assert!(written.contains("\"x\": 1"));
        let cleared = config_with_theme(written, None).unwrap();
        assert_eq!(config_theme_name(cleared.clone()), None);
        assert!(cleared.contains("\"x\""));
        assert!(config_with_theme("[]".into(), None).is_err());
        assert!(config_with_theme(String::new(), Some("a".into())).is_ok());
    }
}

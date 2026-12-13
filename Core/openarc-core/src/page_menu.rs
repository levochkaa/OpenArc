//! A web page's context menu as OpenArc lays it out: what is under the pointer (a link, an image or a player, selected
//! text, an editable field, or the page itself) picks the items and their order. The engine runs the items it has a
//! command for (`Chrome`, by the engine's key); OpenArc's own (`App`) come back to the interface as commands. The
//! engine's spelling, extension, AutoFill and page-defined items keep their places, by group.
//!
//! Titles are the interface's string keys (`browser.context.*`) with the values they take, so each interface shows
//! them in its own language.

/// What the menu was asked over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageMenuContext {
    /// The link's address, or empty.
    pub link: String,
    /// "image", "video", "audio" or empty.
    pub media_type: String,
    /// An image's or a player's address.
    pub source: String,
    /// The selected text.
    pub selection: String,
    pub editable: bool,
    pub can_loop: bool,
    pub can_toggle_controls: bool,
}

/// One of the engine's own items, in its menu's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineMenuItem {
    /// The engine's key ("chrome:<name>" or "chrome:<command id>").
    pub key: String,
    /// "spelling", "extension", "autofill", "services", "custom" or empty.
    pub group: String,
    /// "command", "check", "radio", "submenu", "separator" or "title".
    pub kind: String,
}

/// An item's words: a string key and the values its placeholders take, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMenuTitle {
    pub key: String,
    pub arguments: Vec<String>,
}

impl PageMenuTitle {
    fn plain(key: &str) -> Self {
        Self { key: key.to_owned(), arguments: Vec::new() }
    }
}

/// One item of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageMenuItem {
    /// The engine's item by its key; with no title it keeps the engine's own words.
    Engine {
        key: String,
        title: Option<PageMenuTitle>,
    },
    /// OpenArc's own item: its command comes back to the interface.
    App {
        command: String,
        title: PageMenuTitle,
    },
    Separator,
}

/// How long a selection may run in a title before it is cut with an ellipsis.
const SELECTION_TITLE_LENGTH: usize = 40;

/// The menu for `context`. `allows_link_targets` is false in a Peek card or a small window, which open links in
/// themselves and leave out what needs a tab. `search_engine` names the person's search engine for the Search item
/// (none gives "Search for …"); `search_engine_is_google` offers Search Google for Image. `translate_language` names
/// the person's first language for Translate.
pub fn page_menu(
    context: &PageMenuContext,
    engine_items: &[EngineMenuItem],
    allows_link_targets: bool,
    search_engine: Option<&str>,
    search_engine_is_google: bool,
    translate_language: &str,
) -> Vec<PageMenuItem> {
    let mut menu = Menu { items: Vec::new() };
    let has_link = !context.link.is_empty();
    let has_image = context.media_type == "image";
    let has_video = context.media_type == "video";
    let has_player = has_video || context.media_type == "audio";
    let editable = context.editable;
    let full_selection = context.selection.trim();
    let has_selection = !full_selection.is_empty();
    let selection = if full_selection.chars().count() > SELECTION_TITLE_LENGTH {
        format!("{}…", full_selection.chars().take(SELECTION_TITLE_LENGTH).collect::<String>())
    } else {
        full_selection.to_owned()
    };

    if has_link {
        if allows_link_targets {
            menu.engine("openLinkNewTab", "browser.context.open_link_new_tab");
            menu.app("openLinkInNewWindow", "browser.context.open_link_new_window");
            menu.app("openLinkInSplitView", "browser.context.open_link_split_view");
            menu.app("openLinkInLittleWindow", "browser.context.open_link_little_window");
            menu.app("openLinkInIncognito", "browser.context.open_link_incognito");
        } else {
            menu.app("openLinkInPeek", "browser.context.open_link_new_tab");
        }
        menu.separate();
        menu.engine("saveLinkAs", "browser.context.save_link");
        menu.engine("copyLinkLocation", "browser.context.copy_link");
    }
    if has_player {
        // Loop and Show All Controls first, Picture in Picture after the address items.
        menu.separate();
        if context.can_loop {
            menu.engine("loop", "browser.context.media_loop");
        }
        if context.can_toggle_controls {
            menu.engine("controls", "browser.context.media_controls");
        }
    }
    if has_image || has_player {
        menu.separate();
        if has_image {
            menu.engine("openImageNewTab", "browser.context.open_image_new_tab");
        } else {
            menu.engine("openMediaNewTab", "browser.context.open_media_new_tab");
        }
        if has_video && allows_link_targets {
            menu.engine("saveVideoFrameAs", "browser.context.save_video_frame");
        }
        if has_image {
            menu.engine("saveImageAs", "browser.context.save_image");
        } else {
            menu.engine("saveMediaAs", "browser.context.save_media");
        }
        if has_image && allows_link_targets {
            menu.app("captureImage", "browser.context.capture_image");
        }
        if has_video && allows_link_targets {
            menu.engine("copyVideoFrame", "browser.context.copy_video_frame");
        }
        if has_image {
            menu.engine("copyImage", "browser.context.copy_image");
            menu.engine("copyImageLocation", "browser.context.copy_image_address");
        } else {
            menu.engine("copyMediaLocation", "browser.context.copy_media_address");
        }
        if has_video {
            menu.engine("pictureInPicture", "browser.context.picture_in_picture");
        }
        if has_player && allows_link_targets {
            menu.engine("cast", "browser.context.cast");
        }
        // Google finds an image by its address, offered when Google is the search engine.
        if has_image && allows_link_targets && context.source.starts_with("http") && search_engine_is_google {
            menu.app("searchImage", "browser.context.search_google_for_image");
        }
    }
    let search = |menu: &mut Menu| {
        if !allows_link_targets {
            return;
        }
        let title = match search_engine.filter(|name| !name.is_empty()) {
            Some(name) => PageMenuTitle {
                key: "browser.context.search_engine_for_selection".to_owned(),
                arguments: vec![name.to_owned(), selection.clone()],
            },
            None => PageMenuTitle {
                key: "browser.context.search_for_selection".to_owned(),
                arguments: vec![selection.clone()],
            },
        };
        menu.items.push(PageMenuItem::App { command: "searchForSelection".to_owned(), title });
    };
    // Look Up shows the system's definition, for text outside links.
    let looks_up = has_selection && !has_link && allows_link_targets;
    if looks_up {
        menu.separate();
        menu.items.push(PageMenuItem::Engine {
            key: "chrome:lookUp".to_owned(),
            title: Some(PageMenuTitle {
                key: "browser.context.look_up".to_owned(),
                arguments: vec![selection.clone()],
            }),
        });
        menu.separate();
    }
    if editable {
        if looks_up {
            search(&mut menu);
        }
        menu.engine("emoji", "browser.context.emoji_symbols");
        menu.separate();
        menu.group(engine_items, "spelling");
        menu.separate();
        menu.engine("undo", "browser.context.undo");
        menu.engine("redo", "browser.context.redo");
        menu.separate();
        menu.engine("cut", "browser.context.cut");
        menu.engine("copy", "browser.context.copy");
        menu.engine("paste", "browser.context.paste");
        menu.engine("pasteAndMatchStyle", "browser.context.paste_match_style");
        menu.engine("selectAll", "browser.context.select_all");
        menu.separate();
        menu.group(engine_items, "autofill");
        if has_selection {
            menu.separate();
            menu.engine("print", "browser.context.print");
        }
        if allows_link_targets {
            menu.separate();
            menu.app("importPasswords", "browser.context.import_passwords");
            menu.app("languageSettings", "browser.context.language_settings");
            menu.engine("writingDirection", "browser.context.writing_direction");
        }
    } else if has_selection {
        // Outside links the search comes first; on a link it follows Copy.
        if looks_up {
            search(&mut menu);
        } else {
            menu.separate();
        }
        menu.engine("copy", "browser.context.copy");
        if allows_link_targets {
            menu.app("copyLinkToHighlight", "browser.context.copy_link_to_highlight");
            menu.app("highlightSelection", "browser.context.highlight");
        }
        if !looks_up {
            search(&mut menu);
        }
    }
    let on_page = !has_link && !has_image && !has_player && !has_selection && !editable;
    if on_page {
        // Back and Forward stay dimmed where the page has nowhere to go.
        menu.engine("back", "browser.context.back");
        menu.engine("forward", "browser.context.forward");
        menu.engine("reload", "browser.context.reload");
        menu.separate();
        if allows_link_targets {
            menu.app("savePage", "browser.context.save_page");
        }
        menu.engine("print", "browser.context.print");
        if allows_link_targets {
            // The engine's Cast dialog, which plays the page on a device nearby.
            menu.engine("cast", "browser.context.cast");
            menu.items.push(PageMenuItem::App {
                command: "translatePage".to_owned(),
                title: PageMenuTitle {
                    key: "browser.context.translate_to".to_owned(),
                    arguments: vec![translate_language.to_owned()],
                },
            });
        }
    } else if has_selection && !editable {
        menu.engine("print", "browser.context.print");
    }
    // What the page and extensions add.
    menu.separate();
    menu.group(engine_items, "custom");
    menu.separate();
    menu.group(engine_items, "extension");
    menu.separate();
    if on_page && allows_link_targets {
        // Page Source and Inspect sit together.
        menu.app("viewSource", "browser.context.view_source");
    }
    menu.engine("inspect", "browser.context.inspect");
    if has_selection {
        menu.separate();
        menu.engine("speech", "browser.context.speech");
    }
    menu.items
}

/// Search Google for Image: Google Lens on the image's address.
pub fn image_search_url(source: &str) -> Option<String> {
    let mut lens = crate::web::components::UrlComponents::parse("https://lens.google.com/uploadbyurl")?;
    lens.set_query_items(&[("url", Some(source))]);
    lens.string()
}

/// A language's name in that language ("English", "Deutsch") by its code, for Translate's title; the code itself
/// for a language the table lacks.
pub fn language_name(code: &str) -> String {
    let base = code.split(['-', '_', '.', '@']).next().unwrap_or(code).to_ascii_lowercase();
    match base.as_str() {
        // The POSIX locale ("C", "C.UTF-8") reads English.
        "en" | "c" | "posix" | "" => "English",
        "de" => "Deutsch",
        "fr" => "français",
        "es" => "español",
        "it" => "italiano",
        "pt" => "português",
        "nl" => "Nederlands",
        "pl" => "polski",
        "tr" => "Türkçe",
        "ru" => "русский",
        "uk" => "українська",
        "ka" => "ქართული",
        "ja" => "日本語",
        "zh" => "中文",
        "ko" => "한국어",
        _ => return code.to_owned(),
    }
    .to_owned()
}

struct Menu {
    items: Vec<PageMenuItem>,
}

impl Menu {
    fn engine(&mut self, name: &str, title: &str) {
        self.items
            .push(PageMenuItem::Engine { key: format!("chrome:{name}"), title: Some(PageMenuTitle::plain(title)) });
    }

    fn app(&mut self, command: &str, title: &str) {
        self.items.push(PageMenuItem::App { command: command.to_owned(), title: PageMenuTitle::plain(title) });
    }

    /// A separator, never two in a row nor first.
    fn separate(&mut self) {
        if self.items.last().is_some_and(|item| *item != PageMenuItem::Separator) {
            self.items.push(PageMenuItem::Separator);
        }
    }

    /// The engine's own items of a group, where the layout puts them.
    fn group(&mut self, engine_items: &[EngineMenuItem], name: &str) {
        for item in engine_items.iter().filter(|item| item.group == name && item.kind != "separator") {
            self.items.push(PageMenuItem::Engine { key: item.key.clone(), title: None });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(items: &[PageMenuItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                PageMenuItem::Engine { key, .. } => key.clone(),
                PageMenuItem::App { command, .. } => command.clone(),
                PageMenuItem::Separator => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn an_image_search_takes_the_address_as_a_query() {
        assert_eq!(
            image_search_url("https://example.com/a b.png?x=1&y=2").as_deref(),
            Some("https://lens.google.com/uploadbyurl?url=https://example.com/a%20b.png?x%3D1%26y%3D2")
        );
    }

    #[test]
    fn a_language_is_named_in_itself() {
        assert_eq!(language_name("de-DE"), "Deutsch");
        assert_eq!(language_name("ru"), "русский");
        assert_eq!(language_name("xx"), "xx");
        assert_eq!(language_name("C."), "English");
    }

    #[test]
    fn the_page_itself() {
        let items = page_menu(&PageMenuContext::default(), &[], true, Some("Google"), true, "English");
        assert_eq!(
            keys(&items),
            [
                "chrome:back",
                "chrome:forward",
                "chrome:reload",
                "-",
                "savePage",
                "chrome:print",
                "chrome:cast",
                "translatePage",
                "-",
                "viewSource",
                "chrome:inspect"
            ]
        );
        let translate = items.iter().find_map(|item| match item {
            PageMenuItem::App { command, title } if command == "translatePage" => Some(title.clone()),
            _ => None,
        });
        assert_eq!(translate.map(|title| title.arguments), Some(vec!["English".to_owned()]));
    }

    #[test]
    fn a_link_in_a_peek_card_opens_there() {
        let context = PageMenuContext { link: "https://example.com/".into(), ..Default::default() };
        assert_eq!(
            keys(&page_menu(&context, &[], false, None, false, "English")),
            ["openLinkInPeek", "-", "chrome:saveLinkAs", "chrome:copyLinkLocation", "-", "chrome:inspect"]
        );
    }

    #[test]
    fn a_selection_searches_first_and_cuts_its_title() {
        let context = PageMenuContext { selection: "a".repeat(50), ..Default::default() };
        let items = page_menu(&context, &[], true, Some("Google"), true, "English");
        assert_eq!(
            keys(&items),
            [
                "chrome:lookUp",
                "-",
                "searchForSelection",
                "chrome:copy",
                "copyLinkToHighlight",
                "highlightSelection",
                "chrome:print",
                "-",
                "chrome:inspect",
                "-",
                "chrome:speech"
            ]
        );
        let PageMenuItem::Engine { title: Some(title), .. } = &items[0] else { panic!("no Look Up") };
        assert_eq!(title.arguments, vec![format!("{}…", "a".repeat(40))]);
    }

    #[test]
    fn a_field_keeps_the_engine_groups_in_place() {
        let engine = [
            EngineMenuItem { key: "chrome:50100".into(), group: "spelling".into(), kind: "command".into() },
            EngineMenuItem { key: "chrome:50200".into(), group: "autofill".into(), kind: "command".into() },
            EngineMenuItem { key: "chrome:50300".into(), group: "extension".into(), kind: "command".into() },
        ];
        let context = PageMenuContext { editable: true, ..Default::default() };
        let items = keys(&page_menu(&context, &engine, true, None, false, "English"));
        let at = |key: &str| items.iter().position(|item| item == key).unwrap();
        assert!(at("chrome:emoji") < at("chrome:50100") && at("chrome:50100") < at("chrome:undo"));
        assert!(at("chrome:selectAll") < at("chrome:50200") && at("chrome:50200") < at("importPasswords"));
        assert!(at("chrome:writingDirection") < at("chrome:50300") && at("chrome:50300") < at("chrome:inspect"));
    }
}

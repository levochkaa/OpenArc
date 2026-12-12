//! A page's context menu where the engine leaves it to the shell (the Chrome engine on Windows and Linux, which
//! reports what was under the pointer, `PageEvent::ContextMenu`): the items Chrome's own menu offers for a link, a
//! picture, a selection, a field or the page, drawn by the shell's menu (`ui::popup_menu`), the commands going back
//! to the engine (`PageEngine::context_command`). On the Mac the engine shows the menu itself, with the items the
//! core lays out (`openarc_core::page_menu`, below) as the Mac app's tabs show theirs. And a page's JavaScript
//! dialogs (`alert`, `confirm`, `prompt`), which the engine there hands to the shell too: they show in the shell's
//! dialog over the window.

use gpui::{ClipboardItem, Context, Window, point, px};
use openarc_native::{MenuItem, modifiers};

use super::BrowserWindow;
use crate::engine::{ContextMenuParams, PageDialogKind, PageEngine, PageId};

#[derive(Clone)]
enum Choice {
    None,
    OpenInNewTab(String),
    OpenInSmallWindow(String),
    SaveLink(String),
    Copy(String),
    CopyImage,
    SaveImage(String),
    Search(String),
    Command(&'static str),
    Replace(String),
    AddToDictionary(String),
    Back,
    Forward,
    Reload,
    ViewSource(String),
    Inspect,
}

/// The menu's items for what was under the pointer, in Chrome's order.
fn items(params: &ContextMenuParams, can_go_back: bool, can_go_forward: bool) -> Vec<(MenuItem, Choice)> {
    let mut items: Vec<(MenuItem, Choice)> = Vec::new();
    let section = |items: &mut Vec<(MenuItem, Choice)>| {
        if items.last().is_some_and(|(item, _)| item.title.is_some()) {
            items.push((MenuItem::separator(), Choice::None));
        }
    };
    let control = modifiers::COMMAND;
    if !params.link_url.is_empty() {
        let link = params.link_url.clone();
        items.push((MenuItem::new("Open Link in New Tab", true), Choice::OpenInNewTab(link.clone())));
        items.push((MenuItem::new("Open Link in Small Window", true), Choice::OpenInSmallWindow(link.clone())));
        section(&mut items);
        items.push((MenuItem::new("Save Link As…", true), Choice::SaveLink(link.clone())));
        items.push((MenuItem::new("Copy Link Address", true), Choice::Copy(link)));
    }
    if params.media_type == "image" && !params.src_url.is_empty() {
        section(&mut items);
        let source = params.src_url.clone();
        items.push((MenuItem::new("Open Image in New Tab", true), Choice::OpenInNewTab(source.clone())));
        items.push((MenuItem::new("Save Image As…", true), Choice::SaveImage(source.clone())));
        items.push((MenuItem::new("Copy Image", params.has_image_contents), Choice::CopyImage));
        items.push((MenuItem::new("Copy Image Address", true), Choice::Copy(source)));
    }
    if params.media_type == "video" || params.media_type == "audio" {
        // A player offers it to a cast device: the engine's Cast dialog over the page.
        section(&mut items);
        items.push((MenuItem::new("Cast…", true), Choice::Command("cast")));
    }
    if params.is_editable {
        if !params.misspelled_word.is_empty() {
            section(&mut items);
            if params.dictionary_suggestions.is_empty() {
                items.push((MenuItem::new("No Guesses Found", false), Choice::None));
            }
            for suggestion in params.dictionary_suggestions.iter().take(5) {
                items.push((MenuItem::new(suggestion.clone(), true), Choice::Replace(suggestion.clone())));
            }
            items.push((
                MenuItem::new("Add to Dictionary", true),
                Choice::AddToDictionary(params.misspelled_word.clone()),
            ));
        }
        section(&mut items);
        let edit = |title: &str, enabled: bool, key: &str, flags: u32, command: &'static str| {
            let mut item = MenuItem::new(title, enabled);
            if !key.is_empty() {
                item = item.shortcut(key, flags);
            }
            (item, Choice::Command(command))
        };
        items.push(edit("Undo", params.can_undo, "z", control, "undo"));
        items.push(edit("Redo", params.can_redo, "z", control | modifiers::SHIFT, "redo"));
        items.push((MenuItem::separator(), Choice::None));
        items.push(edit("Cut", params.can_cut, "x", control, "cut"));
        items.push(edit("Copy", params.can_copy, "c", control, "copy"));
        items.push(edit("Paste", params.can_paste, "v", control, "paste"));
        if !params.is_password_field {
            items.push(edit("Paste as Plain Text", params.can_paste, "v", control | modifiers::SHIFT, "paste_plain"));
        }
        items.push(edit("Select All", params.can_select_all, "a", control, "select_all"));
    } else if !params.selection_text.trim().is_empty() {
        section(&mut items);
        items.push((MenuItem::new("Copy", true).shortcut("c", control), Choice::Command("copy")));
        let selection: String = params.selection_text.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown: String = if selection.chars().count() > 32 {
            format!("{}…", selection.chars().take(32).collect::<String>())
        } else {
            selection.clone()
        };
        let engine = crate::ui::settings::prefs::search_engine();
        items.push((
            MenuItem::new(format!("Search {} for “{shown}”", search_engine_name(&engine)), true),
            Choice::Search(selection),
        ));
    }
    if items.is_empty() {
        items.push((MenuItem::new("Back", can_go_back), Choice::Back));
        items.push((MenuItem::new("Forward", can_go_forward), Choice::Forward));
        items.push((MenuItem::new("Reload", true).shortcut("r", control), Choice::Reload));
        items.push((MenuItem::separator(), Choice::None));
        items.push((
            MenuItem::new("View Page Source", !params.page_url.is_empty()),
            Choice::ViewSource(params.page_url.clone()),
        ));
    }
    section(&mut items);
    items.push((MenuItem::new("Inspect", true), Choice::Inspect));
    items
}

fn search_engine_name(engine: &openarc_core::web::search_engine::CoreSearchEngine) -> &'static str {
    use openarc_core::web::search_engine::CoreSearchEngine as Engine;
    match engine {
        Engine::Google => "Google",
        Engine::MicrosoftBing => "Bing",
        Engine::Yahoo => "Yahoo",
        Engine::DuckDuckGo => "DuckDuckGo",
        Engine::Ecosia => "Ecosia",
        Engine::Brave => "Brave",
        Engine::Qwant => "Qwant",
        Engine::Yandex => "Yandex",
        Engine::Baidu => "Baidu",
    }
}

impl BrowserWindow {
    /// The engine asked for a page's context menu: it shows at the point it names, in the page's frame.
    pub(super) fn show_page_context_menu(
        &mut self,
        page: PageId,
        params: ContextMenuParams,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs_by_page.get(&page).cloned() else { return };
        let Some(origin) = self.pages.get(&tab).and_then(|live| live.surface.laid_out()).map(|bounds| bounds.origin)
        else {
            return;
        };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let (can_go_back, can_go_forward) =
            self.session.tab(&tab).map_or((false, false), |tab| (tab.can_go_back, tab.can_go_forward));
        let items = items(&params, can_go_back, can_go_forward);
        let position = origin + point(px(params.x as f32), px(params.y as f32));
        let at = (params.x, params.y);
        let engine = self.engine.clone();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| this.apply_page_menu(page, choice, at, engine.as_ref(), window, cx))
                .ok();
        })
        .detach();
    }

    fn apply_page_menu(
        &mut self,
        page: PageId,
        choice: Choice,
        at: (i32, i32),
        engine: &dyn PageEngine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::None => {}
            Choice::OpenInNewTab(url) => {
                let tab = self.session.open_background_tab(&url);
                self.load_page(&tab, true, window, cx);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            Choice::OpenInSmallWindow(url) => {
                crate::ui::small_window::open(Some(url), cx);
            }
            Choice::SaveLink(url) => engine.context_command(page, "save_link", &url, at),
            Choice::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Choice::CopyImage => engine.context_command(page, "copy_image", "", at),
            Choice::SaveImage(url) => engine.context_command(page, "save_image", &url, at),
            Choice::Search(text) => {
                let url =
                    openarc_core::web::search_engine::search_url(crate::ui::settings::prefs::search_engine(), text);
                let tab = self.session.open_background_tab(&url);
                self.load_page(&tab, true, window, cx);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            Choice::Command(command) => engine.context_command(page, command, "", at),
            Choice::Replace(word) => engine.context_command(page, "replace_misspelling", &word, at),
            Choice::AddToDictionary(word) => engine.context_command(page, "add_to_dictionary", &word, at),
            Choice::Back => engine.command(page, crate::engine::PageCommand::Back),
            Choice::Forward => engine.command(page, crate::engine::PageCommand::Forward),
            Choice::Reload => engine.command(page, crate::engine::PageCommand::Reload),
            Choice::ViewSource(url) => {
                self.session.open_tab(&format!("view-source:{url}"));
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            Choice::Inspect => engine.context_command(page, "inspect", "", at),
        }
    }

    /// A page's JavaScript dialog: the shell's dialog over the window, its answer back to the engine.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_page_dialog(
        &mut self,
        dialog: u64,
        kind: PageDialogKind,
        message: String,
        default_text: String,
        origin: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::ui::dialogs::answer_page_dialog(
            self.engine.clone(),
            dialog,
            kind,
            message,
            default_text,
            origin,
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(items: &[(MenuItem, Choice)]) -> Vec<String> {
        items.iter().map(|(item, _)| item.title.clone().unwrap_or_else(|| "-".to_owned())).collect()
    }

    #[test]
    fn a_page_offers_navigation_and_inspect() {
        let params = ContextMenuParams { page_url: "https://example.com/".to_owned(), ..ContextMenuParams::default() };
        assert_eq!(
            titles(&items(&params, true, false)),
            ["Back", "Forward", "Reload", "-", "View Page Source", "-", "Inspect"]
        );
    }

    #[test]
    fn a_link_offers_its_own_items_first() {
        let params = ContextMenuParams { link_url: "https://example.com/a".to_owned(), ..ContextMenuParams::default() };
        let titles = titles(&items(&params, false, false));
        assert_eq!(titles.first().map(String::as_str), Some("Open Link in New Tab"));
        assert!(titles.contains(&"Copy Link Address".to_owned()));
        assert!(!titles.contains(&"Back".to_owned()));
    }

    #[test]
    fn a_player_offers_cast() {
        let params = ContextMenuParams { media_type: "video".to_owned(), ..ContextMenuParams::default() };
        assert_eq!(titles(&items(&params, false, false)), ["Cast…", "-", "Inspect"]);
    }

    #[test]
    fn a_misspelled_word_offers_its_guesses() {
        let params = ContextMenuParams {
            is_editable: true,
            misspelled_word: "helo".to_owned(),
            dictionary_suggestions: vec!["hello".to_owned(), "help".to_owned()],
            ..ContextMenuParams::default()
        };
        let titles = titles(&items(&params, false, false));
        assert_eq!(&titles[..3], ["hello", "help", "Add to Dictionary"]);
        assert!(titles.contains(&"Paste".to_owned()));
    }
}

// MARK: The Mac's menu

// On the Mac Chrome shows the menu itself and asks for its items first (`openarc_chrome::set_context_menu`): they come
// from the core's layout (`openarc_core::page_menu`), as the Mac app's tabs lay out theirs, Chrome running its own
// items and the shell the core's commands.

thread_local! {
    /// The pages of browser windows' tabs; the others (a Peek card's, a small window's) open links in themselves.
    static TAB_PAGES: std::cell::RefCell<std::collections::HashSet<PageId>> = Default::default();
    /// What each page's last menu was asked over, for the command one of its items sends after.
    #[cfg(target_os = "macos")]
    static MENU_CONTEXTS: std::cell::RefCell<std::collections::HashMap<PageId, MenuContext>> = Default::default();
}

/// A page now shows a browser window's tab.
pub(super) fn note_tab_page(page: PageId) {
    TAB_PAGES.with(|pages| pages.borrow_mut().insert(page));
}

/// A tab's page went away.
pub(super) fn forget_tab_page(page: PageId) {
    TAB_PAGES.with(|pages| pages.borrow_mut().remove(&page));
    #[cfg(target_os = "macos")]
    MENU_CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
}

#[cfg(target_os = "macos")]
#[derive(Clone, Debug, Default)]
struct MenuContext {
    link: String,
    source: String,
    selection: String,
}

/// Lays out every Chrome page's menu from the core and runs its commands in the window of the page's tab.
#[cfg(target_os = "macos")]
pub(super) fn install_mac_menu(cx: &mut gpui::App) {
    let (sender, receiver) = async_channel::unbounded::<(PageId, String)>();
    openarc_chrome::set_context_menu(mac_menu_items, move |page, command| {
        sender.try_send((page, command.to_owned())).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok((page, command)) = receiver.recv().await {
            cx.update(|cx| run_menu_command(page, &command, cx));
        }
    })
    .detach();
}

/// The menu's items as the engine reads them (`BrowserChromeEngine.h`), from what is under the pointer and Chrome's
/// own items, both JSON.
#[cfg(target_os = "macos")]
fn mac_menu_items(page: PageId, context: &str, chrome_items: &str) -> Option<String> {
    use openarc_core::page_menu::{EngineMenuItem, PageMenuContext, PageMenuItem, PageMenuTitle};
    use serde_json::{Value, json};

    let value: Value = serde_json::from_str(context).ok()?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let flag = |key: &str| {
        value
            .get(key)
            .is_some_and(|flag| flag.as_bool().or_else(|| flag.as_i64().map(|number| number != 0)) == Some(true))
    };
    let menu_context = PageMenuContext {
        link: text("link"),
        media_type: text("mediaType"),
        source: text("source"),
        selection: text("selection"),
        editable: flag("editable"),
        can_loop: flag("canLoop"),
        can_toggle_controls: flag("canToggleControls"),
    };
    let engine_items: Vec<EngineMenuItem> = serde_json::from_str::<Vec<Value>>(chrome_items)
        .unwrap_or_default()
        .iter()
        .map(|item| {
            let field = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
            EngineMenuItem { key: field("key"), group: field("group"), kind: field("type") }
        })
        .collect();
    let allows_link_targets = TAB_PAGES.with(|pages| pages.borrow().contains(&page));
    let engine = crate::ui::settings::prefs::search_engine();
    let is_google = matches!(engine, openarc_core::web::search_engine::CoreSearchEngine::Google);
    let items = openarc_core::page_menu::page_menu(
        &menu_context,
        &engine_items,
        allows_link_targets,
        Some(&search_engine_title(&engine)),
        is_google,
        &openarc_chrome::translate_language_name(),
    );
    MENU_CONTEXTS.with(|contexts| {
        contexts.borrow_mut().insert(
            page,
            MenuContext {
                link: menu_context.link.clone(),
                source: menu_context.source.clone(),
                selection: menu_context.selection.trim().to_owned(),
            },
        )
    });
    let words = |title: &PageMenuTitle| {
        let arguments: Vec<&str> = title.arguments.iter().map(String::as_str).collect();
        crate::ui::settings::strings::tf(&title.key, &arguments)
    };
    let answer: Vec<Value> = items
        .iter()
        .map(|item| match item {
            PageMenuItem::Engine { key, title: Some(title) } => json!({ "key": key, "title": words(title) }),
            PageMenuItem::Engine { key, title: None } => json!({ "key": key }),
            PageMenuItem::App { command, title } => json!({ "command": command, "title": words(title) }),
            PageMenuItem::Separator => json!({ "separator": true }),
        })
        .collect();
    serde_json::to_string(&answer).ok()
}

/// The search engine's name as Settings shows it ("Microsoft Bing", "Brave Search"), as the Mac app's menu names it.
#[cfg(target_os = "macos")]
fn search_engine_title(engine: &openarc_core::web::search_engine::CoreSearchEngine) -> String {
    use openarc_core::web::search_engine::CoreSearchEngine as Engine;
    let id = match engine {
        Engine::Google => "google",
        Engine::MicrosoftBing => "microsoft_bing",
        Engine::Yahoo => "yahoo",
        Engine::DuckDuckGo => "duckduckgo",
        Engine::Ecosia => "ecosia",
        Engine::Brave => "brave",
        Engine::Qwant => "qwant",
        Engine::Yandex => "yandex",
        Engine::Baidu => "baidu",
    };
    crate::ui::settings::strings::t(&format!("browser.settings.search_engine.{id}"))
}

/// One of the core's commands, chosen in a page's menu: in the window of the page's tab, or in the page itself for a
/// Peek card's or small window's link.
#[cfg(target_os = "macos")]
fn run_menu_command(page: PageId, command: &str, cx: &mut gpui::App) {
    let context = MENU_CONTEXTS.with(|contexts| contexts.borrow().get(&page).cloned()).unwrap_or_default();
    let windows = super::windows::browser_windows(cx);
    let owner =
        windows.iter().copied().find(|handle| handle.read(cx).is_ok_and(|view| view.tabs_by_page.contains_key(&page)));
    match command {
        "openLinkInLittleWindow" if !context.link.is_empty() => {
            crate::ui::small_window::open(Some(context.link), cx);
            return;
        }
        "openLinkInIncognito" if !context.link.is_empty() => {
            super::windows::new_incognito_window_at(&context.link, cx);
            return;
        }
        "openLinkInNewWindow" if !context.link.is_empty() => {
            super::windows::new_window_at(&context.link, cx);
            return;
        }
        "importPasswords" => {
            crate::ui::onboarding::open_import(cx);
            return;
        }
        "openLinkInPeek" => {
            // A Peek card's or small window's link: its page goes there.
            if let (Some(handle), false) = (windows.first(), context.link.is_empty()) {
                handle.read(cx).map(|view| view.engine.load(page, &context.link)).ok();
            }
            return;
        }
        _ => {}
    }
    let Some(handle) = owner else { return };
    let command = command.to_owned();
    handle
        .update(cx, move |this, window, cx| {
            let action: Option<Box<dyn gpui::Action>> = match command.as_str() {
                "savePage" => Some(Box::new(super::menu_commands::SavePageAs)),
                "viewSource" => Some(Box::new(super::menu_commands::ViewSource)),
                "copyLinkToHighlight" => Some(Box::new(super::menu_commands::CopyUrlAsQuote)),
                "highlightSelection" => Some(Box::new(super::page_extras::HighlightSelection)),
                "translatePage" => Some(Box::new(super::list_commands::TranslatePage)),
                _ => None,
            };
            if let Some(action) = action {
                window.dispatch_action(action, cx);
                return;
            }
            match command.as_str() {
                "openLinkInSplitView" if !context.link.is_empty() => {
                    let Some(anchor) = this.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
                    let opened = this.session.open_tab(&context.link);
                    this.session.open_in_split(&opened, &anchor);
                    this.show_current_tab(window, cx);
                    this.schedule_save(cx);
                }
                "searchForSelection" if !context.selection.is_empty() => {
                    let engine = crate::ui::settings::prefs::search_engine();
                    let url = openarc_core::web::search_engine::search_url(engine, context.selection.clone());
                    this.open_in_new_tab(&url, window, cx);
                }
                "searchImage" if context.source.starts_with("http") => {
                    if let Some(lens) = openarc_core::page_menu::image_search_url(&context.source) {
                        this.open_in_new_tab(&lens, window, cx);
                    }
                }
                "languageSettings" => this.open_in_new_tab("openarc://settings/languages", window, cx),
                // Capture Image's card takes the picture the page fetches, which the shell's engine does not hand
                // over yet.
                other => log::info!("page menu: {other} is not run in the GPUI shell yet"),
            }
        })
        .ok();
}

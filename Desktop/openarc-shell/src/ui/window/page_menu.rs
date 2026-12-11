//! A page's context menu where the engine leaves it to the shell (the Chrome engine on Windows and Linux, which
//! reports what was under the pointer, `PageEvent::ContextMenu`): the items Chrome's own menu offers for a link, a
//! picture, a selection, a field or the page, drawn by the shell's menu (`ui::popup_menu`), the commands going back
//! to the engine (`PageEngine::context_command`). On the Mac the engine shows its own menu. And a page's JavaScript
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

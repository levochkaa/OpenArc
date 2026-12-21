//! A page's context menu where the engine leaves it to the shell (the Chrome engine on Windows and Linux, which
//! reports what was under the pointer, `PageEvent::ContextMenu`): the items Chrome's own menu offers for a link, a
//! picture, a selection, a field or the page, drawn by the shell's menu (`ui::popup_menu`), the commands going back
//! to the engine (`PageEngine::context_command`). On the Mac the engine shows the menu itself, with the items the
//! core lays out (`openarc_core::page_menu`, below) as the Mac app's tabs show theirs. And a page's JavaScript
//! dialogs (`alert`, `confirm`, `prompt`), which the engine there hands to the shell too: they show in the shell's
//! dialog over the window.

use gpui::{ClipboardItem, Context, Window, point, px};
use openarc_core::page_menu::{EngineMenuItem, PageMenuContext, PageMenuItem, PageMenuTitle};
use openarc_native::{MenuItem, modifiers};

use super::BrowserWindow;
use crate::engine::{ContextMenuParams, PageEngine, PageId};

#[derive(Debug, PartialEq, Eq)]
enum LinkWindow {
    Incognito,
    Blank,
    Profile,
}

fn link_window(command: &str, private: bool, spaceless: bool) -> LinkWindow {
    if private || command == "openLinkInIncognito" {
        LinkWindow::Incognito
    } else if spaceless {
        LinkWindow::Blank
    } else {
        LinkWindow::Profile
    }
}

/// What an item of the shell's own menu does.
#[derive(Clone)]
enum Choice {
    None,
    OpenInNewTab(String),
    SaveLink(String),
    Copy(String),
    CopyImage,
    SaveImage(String),
    Command(&'static str),
    Chrome(String),
    Replace(String),
    AddToDictionary(String),
    Back,
    Forward,
    Reload,
    Print,
    Inspect,
    /// One of OpenArc's own commands (`openarc_core::page_menu`), run as on the Mac.
    App(String),
}

/// Preserve the engine's action and submenu depth. The shared layout supplies media titles.
fn chrome_command(command: &crate::engine::ContextCommand, title: Option<&PageMenuTitle>) -> (MenuItem, Choice) {
    let label = title.map(words).unwrap_or_else(|| command.title.clone());
    let mut item = MenuItem::new(label, command.enabled).nested(command.depth);
    item.checked = command.checked;
    let choice = if command.submenu { Choice::None } else { Choice::Chrome(command.key.clone()) };
    (item, choice)
}

/// The menu in the core's order. Older engines supply no extra commands.
fn items(params: &ContextMenuParams, can_go_back: bool, can_go_forward: bool) -> Vec<(MenuItem, Choice)> {
    let context = PageMenuContext {
        link: params.link_url.clone(),
        media_type: params.media_type.clone(),
        source: params.src_url.clone(),
        selection: params.selection_text.clone(),
        editable: params.is_editable,
        can_loop: params.commands.iter().any(|item| item.group == "loop"),
        can_toggle_controls: params.commands.iter().any(|item| item.group == "controls"),
    };
    // The spelling items Chrome's menu has for the word under the pointer.
    let mut engine_items: Vec<_> = params
        .commands
        .iter()
        .map(|item| EngineMenuItem {
            key: item.key.clone(),
            group: item.group.clone(),
            kind: if item.submenu { "submenu" } else { "command" }.into(),
        })
        .collect();
    if params.is_editable && !params.misspelled_word.is_empty() {
        let spelling = |key: String| EngineMenuItem { key, group: "spelling".to_owned(), kind: "command".to_owned() };
        if params.dictionary_suggestions.is_empty() {
            engine_items.push(spelling("spelling:none".to_owned()));
        }
        for index in 0..params.dictionary_suggestions.len().min(5) {
            engine_items.push(spelling(format!("spelling:replace:{index}")));
        }
        engine_items.push(spelling("spelling:add".to_owned()));
    }
    let engine = crate::ui::settings::prefs::search_engine();
    let is_google = matches!(engine, openarc_core::web::search_engine::CoreSearchEngine::Google);
    let language = openarc_core::page_menu::language_name(&super::translation::target_language());
    let layout = openarc_core::page_menu::page_menu(
        &context,
        &engine_items,
        true,
        Some(&search_engine_title(&engine)),
        is_google,
        &language,
    );
    let control = modifiers::COMMAND;
    let link = params.link_url.clone();
    let source = params.src_url.clone();
    let mut items: Vec<(MenuItem, Choice)> = Vec::new();
    for item in layout {
        let entry = match item {
            PageMenuItem::Separator => Some((MenuItem::separator(), Choice::None)),
            PageMenuItem::App { command, title } => Some((MenuItem::new(words(&title), true), Choice::App(command))),
            PageMenuItem::Engine { key, title } => {
                let named = |enabled: bool, choice: Choice| {
                    title.as_ref().map(|title| (MenuItem::new(words(title), enabled), choice))
                };
                let edit = |enabled: bool, key: &str, flags: u32, command: &'static str| {
                    named(enabled, Choice::Command(command)).map(|(item, choice)| (item.shortcut(key, flags), choice))
                };
                match key.trim_start_matches("chrome:") {
                    "openLinkNewTab" => named(true, Choice::OpenInNewTab(link.clone())),
                    "saveLinkAs" => named(true, Choice::SaveLink(link.clone())),
                    "copyLinkLocation" => named(true, Choice::Copy(link.clone())),
                    "openImageNewTab" | "openMediaNewTab" => named(true, Choice::OpenInNewTab(source.clone())),
                    "saveImageAs" | "saveMediaAs" => named(true, Choice::SaveImage(source.clone())),
                    "copyImage" => named(params.has_image_contents, Choice::CopyImage),
                    "copyImageLocation" | "copyMediaLocation" => named(true, Choice::Copy(source.clone())),
                    "cast" => named(true, Choice::Command("cast")),
                    "undo" => edit(params.can_undo, "z", control, "undo"),
                    "redo" => edit(params.can_redo, "z", control | modifiers::SHIFT, "redo"),
                    "cut" => edit(params.can_cut, "x", control, "cut"),
                    // Outside a field Copy copies the selection.
                    "copy" => edit(!params.is_editable || params.can_copy, "c", control, "copy"),
                    "paste" => edit(params.can_paste, "v", control, "paste"),
                    "pasteAndMatchStyle" if !params.is_password_field => {
                        edit(params.can_paste, "v", control | modifiers::SHIFT, "paste_plain")
                    }
                    "selectAll" => edit(params.can_select_all, "a", control, "select_all"),
                    "back" => named(can_go_back, Choice::Back),
                    "forward" => named(can_go_forward, Choice::Forward),
                    "reload" => named(true, Choice::Reload).map(|(item, choice)| (item.shortcut("r", control), choice)),
                    "print" => named(true, Choice::Print),
                    "inspect" => named(true, Choice::Inspect),
                    "spelling:none" => Some((
                        MenuItem::new(crate::ui::settings::ts("browser.spelling.no_guesses"), false),
                        Choice::None,
                    )),
                    "spelling:add" => Some((
                        MenuItem::new(crate::ui::settings::ts("browser.spelling.add_to_dictionary"), true),
                        Choice::AddToDictionary(params.misspelled_word.clone()),
                    )),
                    spelling if spelling.starts_with("spelling:replace:") => spelling
                        .trim_start_matches("spelling:replace:")
                        .parse::<usize>()
                        .ok()
                        .and_then(|index| params.dictionary_suggestions.get(index))
                        .map(|word| (MenuItem::new(word.clone(), true), Choice::Replace(word.clone()))),
                    name => params
                        .commands
                        .iter()
                        .find(|row| row.key == key || row.group == name && row.depth == 0)
                        .map(|row| chrome_command(row, title.as_ref())),
                }
            }
        };
        let Some(entry) = entry else { continue };
        // No separator first, after another or last.
        if entry.0.title.is_none() && items.last().is_none_or(|(last, _)| last.title.is_none()) {
            continue;
        }
        items.push(entry);
    }
    while items.last().is_some_and(|(last, _)| last.title.is_none()) {
        items.pop();
    }
    items
}

/// An item's words, from the Mac app's strings.
fn words(title: &PageMenuTitle) -> String {
    let arguments: Vec<&str> = title.arguments.iter().map(String::as_str).collect();
    crate::ui::settings::strings::tf(&title.key, &arguments)
}

/// The search engine's name as Settings shows it ("Microsoft Bing", "Brave Search"), as the Mac app's menu names it.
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

/// What a page's menu was asked over, for the command one of its items sends after.
#[derive(Clone, Debug, Default)]
pub(super) struct MenuContext {
    link: String,
    source: String,
    selection: String,
}

/// Only the WebKitGTK bridge reports device pixels. Keep subpoints until GPUI positions the popup.
#[cfg(any(target_os = "linux", test))]
fn linux_menu_offset(engine: &str, (x, y): (i32, i32), window_scale: f32) -> (f32, f32) {
    let scale = if engine == "webkit" { window_scale } else { 1.0 };
    (x as f32 / scale, y as f32 / scale)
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
        let context = MenuContext {
            link: params.link_url.clone(),
            source: params.src_url.clone(),
            selection: params.selection_text.trim().to_owned(),
        };
        let at = (params.x, params.y);
        #[cfg(target_os = "linux")]
        let (x, y) = linux_menu_offset(self.engine.page_engine_name(page), at, window.scale_factor());
        #[cfg(not(target_os = "linux"))]
        let (x, y) = (params.x as f32, params.y as f32);
        let position = origin + point(px(x), px(y));
        let engine = self.engine.clone();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| {
                this.apply_page_menu(page, choice, &context, at, engine.as_ref(), window, cx)
            })
            .ok();
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_page_menu(
        &mut self,
        page: PageId,
        choice: Choice,
        context: &MenuContext,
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
            Choice::SaveLink(url) => engine.context_command(page, "save_link", &url, at),
            Choice::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Choice::CopyImage => engine.context_command(page, "copy_image", "", at),
            Choice::SaveImage(url) => engine.context_command(page, "save_image", &url, at),
            Choice::Command(command) => {
                #[cfg(target_os = "linux")]
                if crate::platform::is_wayland() && matches!(command, "paste" | "paste_plain") {
                    crate::platform::wayland::import_clipboard(engine, page, cx);
                }
                engine.context_command(page, command, "", at)
            }
            Choice::Chrome(key) => engine.context_command(page, "menu_item", &key, at),
            Choice::Replace(word) => engine.context_command(page, "replace_misspelling", &word, at),
            Choice::AddToDictionary(word) => engine.context_command(page, "add_to_dictionary", &word, at),
            Choice::Back => engine.command(page, crate::engine::PageCommand::Back),
            Choice::Forward => engine.command(page, crate::engine::PageCommand::Forward),
            Choice::Reload => engine.command(page, crate::engine::PageCommand::Reload),
            Choice::Print => engine.print(page),
            Choice::Inspect => engine.context_command(page, "inspect", "", at),
            Choice::App(command) => self.run_page_menu_command(page, &command, context, window, cx),
        }
    }

    /// One of OpenArc's own items of a page's menu (`openarc_core::page_menu`), as the Mac app runs them.
    pub(super) fn run_page_menu_command(
        &mut self,
        page: PageId,
        command: &str,
        context: &MenuContext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link = context.link.clone();
        match command {
            "openLinkInNewWindow" | "openLinkInIncognito" if !link.is_empty() => {
                let destination = link_window(command, self.is_incognito(), self.is_spaceless());
                let Some(source) = window.window_handle().downcast::<BrowserWindow>() else { return };
                let profile = self.session.window_profile().to_owned();
                // Reading the source frame and session needs a second update of this window.
                // Let the menu finish its update first.
                cx.defer(move |cx| match destination {
                    LinkWindow::Incognito => super::windows::new_incognito_window_at(&link, cx),
                    LinkWindow::Blank => super::windows::open_blank_window(&profile, Some(&link), cx),
                    LinkWindow::Profile => super::windows::open_new_window(source, Some(&link), cx),
                });
            }
            "openLinkInLittleWindow" if !link.is_empty() => {
                crate::ui::small_window::open_from(Some(link), self.small_window_source(cx.entity_id()), cx);
            }
            "openLinkInSplitView" if !link.is_empty() => {
                let Some(anchor) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
                let opened = self.session.open_tab(&link);
                self.session.open_in_split(&opened, &anchor);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            "openLinkInPeek" if !link.is_empty() => self.engine.load(page, &link),
            "searchForSelection" if !context.selection.is_empty() => {
                let engine = crate::ui::settings::prefs::search_engine();
                let url = openarc_core::web::search_engine::search_url(engine, context.selection.clone());
                self.open_in_new_tab(&url, window, cx);
            }
            "searchImage" => {
                if let Some(lens) = openarc_core::page_menu::image_search_url(&context.source) {
                    self.open_in_new_tab(&lens, window, cx);
                }
            }
            "captureImage" if !context.source.is_empty() => self.capture_page_image(page, &context.source, window, cx),
            "importPasswords" => {
                if let Some(target) = window.window_handle().downcast::<BrowserWindow>() {
                    crate::ui::settings::import::start(target, None, cx);
                }
            }
            "languageSettings" => self.open_in_new_tab("openarc://settings/languages", window, cx),
            "savePage" => window.dispatch_action(Box::new(super::menu_commands::SavePageAs), cx),
            "viewSource" => window.dispatch_action(Box::new(super::menu_commands::ViewSource), cx),
            "copyLinkToHighlight" => window.dispatch_action(Box::new(super::menu_commands::CopyUrlAsQuote), cx),
            "highlightSelection" => window.dispatch_action(Box::new(super::page_extras::HighlightSelection), cx),
            "translatePage" => window.dispatch_action(Box::new(super::list_commands::TranslatePage), cx),
            other => log::info!("page menu: {other} has nothing to act on"),
        }
    }

    /// Capture Image: the picture from the page (its own engine's fetch, else the page reading it, else the address
    /// loaded here), then the capture card over the page, as the Mac app presents it.
    fn capture_page_image(&mut self, page: PageId, source: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, receiver) = async_channel::bounded::<Option<Vec<u8>>>(1);
        self.engine.download_image(
            page,
            source,
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        let source = source.to_owned();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut png = receiver.recv().await.ok().flatten();
            if png.is_none() && source.starts_with("http") {
                png = executor
                    .spawn(async move {
                        let (status, body) = openarc_native::request("GET", &source, &[], None)?;
                        if !(200..300).contains(&status) {
                            return None;
                        }
                        crate::engine::png_bytes(&body)
                    })
                    .await;
            }
            let Some(png) = png else {
                log::info!("page menu: the image could not be fetched");
                return;
            };
            this.update_in(cx, |this, window, cx| {
                use super::area_capture::AreaCaptureHost as _;
                this.present_captured_image(png, window, cx);
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_link_menu_stays_at_the_pointer_when_the_page_and_window_use_different_units() {
        // Page origin (456, 144), right click (1008, 397) in the 2x XWayland run.
        assert_eq!(linux_menu_offset("webkit", (552, 253), 2.0), (276., 126.5));
        assert_eq!(linux_menu_offset("webkit", (552, 253), 1.0), (552., 253.));
        assert_eq!(linux_menu_offset("webkit", (375, 150), 1.5), (250., 100.));
        for engine in ["chrome", "ladybird"] {
            assert_eq!(linux_menu_offset(engine, (276, 126), 2.0), (276., 126.));
        }
    }

    #[test]
    fn a_link_never_leaves_its_private_or_temporary_session_for_a_saved_profile() {
        for spaceless in [false, true] {
            assert_eq!(link_window("openLinkInNewWindow", true, spaceless), LinkWindow::Incognito);
            assert_eq!(link_window("openLinkInIncognito", false, spaceless), LinkWindow::Incognito);
        }
        assert_eq!(link_window("openLinkInNewWindow", false, true), LinkWindow::Blank);
        assert_eq!(link_window("openLinkInNewWindow", false, false), LinkWindow::Profile);
    }

    fn titles(items: &[(MenuItem, Choice)]) -> Vec<String> {
        items.iter().map(|(item, _)| item.title.clone().unwrap_or_else(|| "-".to_owned())).collect()
    }

    #[test]
    fn a_page_offers_navigation_save_translate_and_inspect() {
        let params = ContextMenuParams { page_url: "https://example.com/".to_owned(), ..ContextMenuParams::default() };
        let titles = titles(&items(&params, true, false));
        assert_eq!(&titles[..4], ["Back", "Forward", "Reload", "-"]);
        assert!(titles.contains(&"Save As…".to_owned()) && titles.contains(&"View Page Source".to_owned()));
        assert!(titles.iter().any(|title| title.starts_with("Translate to ")));
        assert_eq!(titles.last().map(String::as_str), Some("Inspect"));
    }

    #[test]
    fn a_link_offers_the_window_items_first() {
        let params = ContextMenuParams { link_url: "https://example.com/a".to_owned(), ..ContextMenuParams::default() };
        let titles = titles(&items(&params, false, false));
        assert_eq!(
            &titles[..6],
            [
                "Open Link in New Tab",
                "Open Link in New Window",
                "Open Link in Split View",
                "Open Link in Small Window",
                "Open Link in Incognito Window",
                "-"
            ]
        );
        assert!(titles.contains(&"Copy Link Address".to_owned()));
        assert!(!titles.contains(&"Back".to_owned()));
    }

    #[test]
    fn chrome_commands_keep_their_group_state_and_unique_action() {
        let params = ContextMenuParams::from_json(
            r#"{"media_type":"video","is_editable":true,"commands":[
          {"key":"1","depth":0,"group":"extension","title":"Tools","enabled":true,"submenu":true},
          {"key":"2","depth":1,"group":"extension","title":"Mark","enabled":true,"checked":true},
          {"key":"3","depth":0,"group":"autofill","title":"Fill","enabled":false},
          {"key":"4","depth":0,"group":"pictureInPicture","title":"PiP","enabled":true}
        ]}"#,
        );
        let menu = items(&params, false, false);
        let row = |key: &str| &menu.iter().find(|(_, c)| matches!(c, Choice::Chrome(id) if id == key)).unwrap().0;
        assert_eq!(row("2").depth, 1);
        assert!(row("2").checked);
        assert!(!row("3").enabled);
        assert_eq!(row("4").title.as_deref(), Some("Picture in Picture"));
    }

    #[test]
    fn a_player_without_engine_commands_offers_cast_only() {
        let params = ContextMenuParams {
            media_type: "video".to_owned(),
            src_url: "https://example.com/a.mp4".to_owned(),
            ..ContextMenuParams::default()
        };
        let titles = titles(&items(&params, false, false));
        assert!(titles.contains(&"Cast…".to_owned()));
        assert!(!titles.contains(&"Picture in Picture".to_owned()) && !titles.contains(&"Loop".to_owned()));
        assert!(titles.windows(2).all(|pair| pair != ["-", "-"]) && titles.first().map(String::as_str) != Some("-"));
    }

    #[test]
    fn a_misspelled_word_offers_its_guesses_in_the_spelling_place() {
        let params = ContextMenuParams {
            is_editable: true,
            misspelled_word: "helo".to_owned(),
            dictionary_suggestions: vec!["hello".to_owned(), "help".to_owned()],
            ..ContextMenuParams::default()
        };
        let titles = titles(&items(&params, false, false));
        assert_eq!(&titles[..3], ["hello", "help", "Add to Dictionary"]);
        let at = |title: &str| titles.iter().position(|each| each == title).unwrap();
        assert!(at("Add to Dictionary") < at("Undo") && at("Select All") < at("Import Passwords"));
    }

    #[test]
    fn an_image_offers_capture_and_google_lens_by_the_search_engine() {
        let params = ContextMenuParams {
            media_type: "image".to_owned(),
            src_url: "https://example.com/a.png".to_owned(),
            has_image_contents: true,
            ..ContextMenuParams::default()
        };
        let titles = titles(&items(&params, false, false));
        assert!(titles.contains(&"Capture Image…".to_owned()) && titles.contains(&"Copy Image".to_owned()));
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
    super::peek::note_pinned_page(page, None);
    TAB_PAGES.with(|pages| pages.borrow_mut().remove(&page));
    #[cfg(target_os = "macos")]
    MENU_CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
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

/// One of the core's commands, chosen in a page's menu: in the window of the page's tab, or in the page itself for a
/// Peek card's or small window's link.
#[cfg(target_os = "macos")]
fn run_menu_command(page: PageId, command: &str, cx: &mut gpui::App) {
    let context = MENU_CONTEXTS.with(|contexts| contexts.borrow().get(&page).cloned()).unwrap_or_default();
    let windows = super::windows::browser_windows(cx);
    let owner =
        windows.iter().copied().find(|handle| handle.read(cx).is_ok_and(|view| view.tabs_by_page.contains_key(&page)));
    let Some(handle) = owner.or_else(|| windows.first().copied()) else { return };
    let command = command.to_owned();
    handle.update(cx, move |this, window, cx| this.run_page_menu_command(page, &command, &context, window, cx)).ok();
}

//! The app's commands among the command bar's rows for typed text, as the Mac app's `commandActionSuggestions` lists
//! them: the commands of Settings ▸ Shortcuts the shell does and the window can do now, found by their titles, other
//! words and shortcut, at most six, in the commands' order, each with its symbol on a tile and its shortcut.

use openarc_core::shortcuts::CoreShortcut;

use crate::ui::{
    app_menu::MenuState,
    settings::{
        self,
        shortcut_catalog::{COMMAND_BAR, COMMANDS},
        strings::{t, tf},
    },
    shortcut_overrides,
};

use super::super::{BrowserWindow, FocusSplitPane};

/// The command bar lists at most this many commands (`maximumActions`).
const MAXIMUM: usize = 6;
/// A command row's address in the core's list, which the window reads back.
pub(crate) const ROW_PREFIX: &str = "openarc-command:";

/// A command as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CommandRow {
    pub id: String,
    pub title: String,
    pub symbol: String,
    /// Its shortcut as the badge shows it, such as "⇧⌘T".
    pub shortcut: Option<String>,
}

impl BrowserWindow {
    /// The commands typed text finds, for the command bar.
    pub(in super::super) fn command_rows(&self, query: &str) -> Vec<CommandRow> {
        let state = self.menu_state.clone().unwrap_or_default();
        let allowed = self.command_check(&state);
        let overridden = settings::shortcuts::overridden();
        let candidates: Vec<(usize, String)> = COMMANDS
            .iter()
            .enumerate()
            .filter(|(_, (id, ..))| allowed(id))
            .map(|(index, (id, ..))| (index, (*id).to_owned()))
            .collect();
        let shortcut = |index| command_shortcut(index, &overridden);
        let words: Vec<Vec<String>> = candidates
            .iter()
            .map(|(index, id)| {
                let (_, title_key, title_argument, ..) = COMMANDS[*index];
                let (_, help_key, help_argument, aliases, _) = COMMAND_BAR[*index];
                let (key, modifiers) = shortcut(*index);
                let label = shortcut_label(&key, modifiers);
                [title(title_key, title_argument), title(help_key, help_argument), id.clone()]
                    .into_iter()
                    // The title its row shows now, such as Unpin Tab for a pinned one.
                    .chain(display_title(id, &state))
                    .chain(aliases.iter().map(|alias| (*alias).to_owned()))
                    .chain(openarc_core::command_bar::shortcut_search_aliases(&key, modifiers))
                    .chain(label)
                    .collect()
            })
            .collect();
        let mut rows: Vec<_> = openarc_core::command_bar::matching_commands(query, &words, MAXIMUM)
            .into_iter()
            .filter_map(|found| candidates.get(found))
            .map(|(index, id)| {
                let (_, title_key, title_argument, ..) = COMMANDS[*index];
                let (key, modifiers) = shortcut(*index);
                CommandRow {
                    id: id.clone(),
                    title: display_title(id, &state).unwrap_or_else(|| title(title_key, title_argument)),
                    symbol: COMMAND_BAR[*index].4.to_owned(),
                    shortcut: shortcut_label(&key, modifiers),
                }
            })
            .collect();
        if let Some(row) = report_row(query) {
            rows.insert(0, row);
            rows.truncate(MAXIMUM);
        }
        rows
    }
}

// Also searchable when there is no page and no shortcuts are assigned.
fn report_row(query: &str) -> Option<CommandRow> {
    let title = t("browser.menu.report_issue");
    openarc_core::command_bar::matches_report_issue(query, &title).then_some(CommandRow {
        id: "reportIssue".into(),
        title,
        symbol: "envelope.fill".into(),
        shortcut: None,
    })
}

fn command_shortcut(index: usize, overrides: &[(String, CoreShortcut, CoreShortcut)]) -> (String, u64) {
    let (id, _, _, key, modifiers) = COMMANDS[index];
    match overrides.iter().find(|(command, ..)| command == id) {
        Some((_, _, shortcut)) => (shortcut.key_equivalent.clone(), shortcut.modifiers),
        None => {
            let shortcut = settings::shortcuts::command_default(id, key, modifiers);
            (shortcut.key_equivalent, shortcut.modifiers)
        }
    }
}

/// Named actions backed by a command show its current shortcut, including an unassigned override.
pub(in super::super) fn command_badge(id: &str) -> Option<String> {
    let index = COMMANDS.iter().position(|(command, ..)| *command == id)?;
    let (key, modifiers) = command_shortcut(index, &settings::shortcuts::overridden());
    shortcut_label(&key, modifiers)
}

fn shortcut_label(key: &str, modifiers: u64) -> Option<String> {
    (!key.is_empty())
        .then(|| crate::ui::shortcut_text::resolved(&openarc_core::command_bar::shortcut_display_text(key, modifiers)))
}

impl BrowserWindow {
    /// One check per command list. Counting sidebar rows visits every tab, so single split commands skip it.
    pub(crate) fn command_check<'a>(&'a self, state: &'a MenuState) -> impl Fn(&str) -> bool + 'a {
        let facts = std::cell::LazyCell::new(move || self.command_facts());
        move |id| {
            use crate::session::SplitInsertion;
            let insertion = match id {
                "addTopSplit" | "addLeftSplit" => Some(SplitInsertion::Before),
                "addBottomSplit" | "addRightSplit" => Some(SplitInsertion::After),
                "addSplitView" => Some(SplitInsertion::End),
                _ => None,
            };
            if let Some(insertion) = insertion {
                return shortcut_overrides::action(id).is_some() && self.split_prompt(insertion).is_some();
            }
            if let Some(action) = FocusSplitPane::for_command(id) {
                return self.shown_split().is_some_and(|group| match action {
                    FocusSplitPane::Index(i) => i < group.tab_ids.len(),
                    _ => true,
                });
            }
            shortcut_overrides::action(id).is_some() && available(id, state, &facts)
        }
    }

    fn command_facts(&self) -> Facts {
        let shown = self.session.shown_tab();
        let zoom = self.shown_page().map(|page| crate::ui::zoom::percent(self.engine.zoom_level(page)));
        let space = &self.session.selected_space().id;
        Facts {
            has_tab: shown.is_some(),
            zoom,
            sidebar_items: self.session.sidebar_item_tabs().len(),
            away_from_pinned: shown.is_some_and(|tab| tab.is_away_from_pinned()),
            folders_to_collapse: self.session.can_set_folders_expanded(space, false),
            folders_to_expand: self.session.can_set_folders_expanded(space, true),
            web_page: shown.is_some_and(|tab| tab.url().starts_with("http")),
            unmuted_tab: self.has_unmuted_tab(),
            muted_tab: self.has_muted_tab(),
            loading: shown.is_some_and(|tab| tab.loading),
            can_go_forward: shown.is_some_and(|tab| tab.can_go_forward),
            incognito: self.is_incognito(),
        }
    }
}

/// The new documents and the internal pages typed text names, as the Mac app's `newDocumentSuggestions` and
/// `internalPageSuggestions` find them: each one's title, address and the address shown after the title (an
/// internal page's own). New documents need three letters and come first, the preferred writing app's leading.
pub(crate) fn document_and_page_rows(query: &str) -> Vec<(String, String, Option<String>)> {
    use openarc_core::new_documents::{CoreNewDocument, new_document_url, new_documents_matching};
    const DOCUMENTS: [(CoreNewDocument, &str); 8] = [
        (CoreNewDocument::GoogleDoc, "browser.new_document.google_doc"),
        (CoreNewDocument::WordDocument, "browser.new_document.word"),
        (CoreNewDocument::NotionPage, "browser.new_document.notion"),
        (CoreNewDocument::GoogleSheet, "browser.new_document.google_sheet"),
        (CoreNewDocument::GoogleSlides, "browser.new_document.google_slides"),
        (CoreNewDocument::Figma, "browser.new_document.figma"),
        (CoreNewDocument::FigJam, "browser.new_document.figjam"),
        (CoreNewDocument::Meeting, "browser.new_document.meeting"),
    ];
    let preferred = match settings::prefs::active_profile_settings().new_documents_app.as_str() {
        "word" => CoreNewDocument::WordDocument,
        "notion" => CoreNewDocument::NotionPage,
        _ => CoreNewDocument::GoogleDoc,
    };
    let titles: Vec<String> = DOCUMENTS.iter().map(|(_, key)| t(key)).collect();
    let mut rows: Vec<(String, String, Option<String>)> =
        new_documents_matching(query.to_owned(), preferred, titles.clone())
            .into_iter()
            .filter_map(|document| {
                let index = DOCUMENTS.iter().position(|(kind, _)| *kind == document)?;
                Some((titles[index].clone(), new_document_url(document), None))
            })
            .collect();
    // Found by their names, addresses and other words, as commands are.
    let pages = openarc_core::web::internal_urls::internal_pages();
    let words: Vec<Vec<String>> = pages
        .iter()
        .map(|page| [page.title.clone(), page.detail.clone()].into_iter().chain(page.aliases.clone()).collect())
        .collect();
    rows.extend(
        openarc_core::command_bar::matching_commands(query, &words, MAXIMUM)
            .into_iter()
            .filter_map(|index| pages.get(index))
            .map(|page| (page.title.clone(), page.url_string.clone(), Some(page.detail.clone()))),
    );
    rows
}

/// The window's state beside the menus' that the commands depend on.
#[derive(Clone, Copy, Default)]
struct Facts {
    has_tab: bool,
    /// The shown page's zoom, in percent.
    zoom: Option<i64>,
    /// How many places Go to Sidebar Item, Next Tab and Previous Tab go through.
    sidebar_items: usize,
    /// The shown tab is pinned and shows another page than its pinned one.
    away_from_pinned: bool,
    /// The Space has expanded folders, or collapsed ones.
    folders_to_collapse: bool,
    folders_to_expand: bool,
    /// The shown page's address starts with `http`, as Translate Page asks.
    web_page: bool,
    /// Some tab plays sound, or is silenced.
    unmuted_tab: bool,
    muted_tab: bool,
    loading: bool,
    can_go_forward: bool,
    incognito: bool,
}

fn title(key: &str, argument: &str) -> String {
    if key.is_empty() {
        String::new()
    } else if argument.is_empty() {
        t(key)
    } else {
        tf(key, &[argument])
    }
}

/// A switch's title as its state makes it (`commandDisplayText`).
fn display_title(id: &str, state: &MenuState) -> Option<String> {
    Some(match id {
        "toggleBookmarksBar" => {
            if state.bookmarks_bar {
                t("browser.bookmarks.hide_bar_action")
            } else {
                t("browser.settings.content.show_bookmarks_bar")
            }
        }
        "toggleSplitOrientation" => t(if state.split_vertical {
            "browser.split.convert_to_horizontal"
        } else {
            "browser.split.convert_to_vertical"
        }),
        "toggleSidebarRail" => t(if state.sidebar_rail {
            "browser.menu.show_sidebar_titles"
        } else {
            "browser.menu.show_only_sidebar_icons"
        }),
        "toggleSidebarPosition" => {
            t(if state.sidebar_on_right { "browser.menu.move_sidebar_left" } else { "browser.menu.move_sidebar_right" })
        }
        "expandCurrentSplit" => t(if state.split_expanded {
            "browser.menu.show_all_split_panes"
        } else {
            "browser.menu.expand_current_split"
        }),
        "toggleSiteToolbar" => {
            t(if state.site_toolbar { "browser.menu.hide_toolbar" } else { "browser.menu.show_toolbar" })
        }
        "togglePinTab" => t(if state.shown_pinned { "browser.menu.unpin_tab" } else { "browser.menu.pin_tab" }),
        _ => return None,
    })
}

/// Whether the window can do the command now (`isCommandBarActionAvailable`).
fn available(id: &str, state: &MenuState, facts: &Facts) -> bool {
    let extra = &state.extra;
    let Facts {
        has_tab,
        zoom,
        sidebar_items,
        away_from_pinned,
        folders_to_collapse,
        folders_to_expand,
        web_page,
        unmuted_tab,
        muted_tab,
        loading,
        can_go_forward,
        incognito,
    } = *facts;
    match id {
        "restoreLastClosedTab" => extra.can_restore_closed,
        "restoreData" => !incognito && extra.can_restore_data,
        "toggleStayOnTop" => extra.can_stay_on_top,
        "shareTab" => has_tab && crate::platform::SHARES,
        "stopLoading" => loading,
        "developerTools"
        | "inspectElements"
        | "javaScriptConsole"
        | "networkInspector"
        | "savePage"
        | "printPage"
        | "toggleBookmark"
        | "copyLink"
        | "copyLinkAsMarkdown"
        | "findInPage"
        | "archiveTab"
        | "duplicateTab"
        | "renameTab"
        | "revealCurrentTab"
        | "captureFullPage"
        | "reload"
        | "forceReload"
        | "clearCacheAndRefresh"
        | "clearCookiesAndRefresh" => has_tab,
        "resetTabToPinnedURL" => away_from_pinned,
        // The Mac app's command list keeps Jump to Selection off, as Find and Replace.
        "jumpToSelection" => false,
        "collapseAllFolders" => folders_to_collapse,
        "expandAllFolders" => folders_to_expand,
        "zoomIn" => {
            zoom.is_some_and(|zoom| zoom < crate::ui::zoom::PERCENTAGES[crate::ui::zoom::PERCENTAGES.len() - 1])
        }
        "zoomOut" => zoom.is_some_and(|zoom| zoom > crate::ui::zoom::PERCENTAGES[0]),
        "resetZoom" => zoom.is_some_and(|zoom| zoom != 100),
        "newChat" | "toggleChat" => extra.supports_chats,
        "goToLastSidebarItem" => sidebar_items > 0,
        "translatePage" => web_page,
        "muteAllTabs" => unmuted_tab,
        "unmuteAllTabs" => muted_tab,
        "showMobileTabs" => true,
        id if id.starts_with("goToSidebarItem") => {
            id["goToSidebarItem".len()..].parse::<usize>().is_ok_and(|place| sidebar_items >= place)
        }
        "toggleDeveloperMode" => extra.developer_mode.is_some(),
        "editBoost" | "hideDistractingItems" => state.can_edit_boost,
        "newNote" | "importNotes" => extra.supports_notes,
        "newNoteInSplitView" => extra.supports_notes && state.can_add_split,
        "exportNotes" => extra.can_export_notes,
        "whatsNew" | "supportOpenArc" => true,
        "togglePictureInPicture" => extra.can_picture_in_picture,
        "joinMeeting" => extra.can_join_meeting,
        "viewSource" | "copyLinkAsQuote" => extra.web_page,
        "viewArchive" | "clearArchive" => extra.can_browse_archive,
        "describeBoost" => state.can_describe_boost,
        "watchPage" => state.can_watch_page && !incognito,
        "viewDownloads" => !incognito,
        "viewLibrary" | "viewMedia" => extra.supports_spaces,
        "viewEasels" => extra.can_view_easels,
        "viewBoosts" => extra.can_view_boosts,
        "goForward" => can_go_forward,
        "selectNextTab" | "selectPreviousTab" => sidebar_items > 0,
        // The command bar lists Next Tab and Previous Tab once.
        "selectNextTabAlternate" | "selectPreviousTabAlternate" => false,
        // From the command bar, Exit would only close the bar.
        "exit" => false,
        "toggleSiteDarkMode" | "toggleVideoViewer" | "summarizePage" | "toggleReader" => state.can_use_page_tools,
        "highlightSelection" => state.can_highlight_selection,
        "backToSearchResults" | "goBack" => state.can_go_back,
        "findNext" | "findPrevious" => extra.can_step_find,
        "togglePinTab" => extra.can_toggle_pin || state.shown_pinned,
        "pasteURLAsNewTab" => extra.can_paste_url,
        "resetSpaceTabs" => extra.can_reset_space,
        "captureArea" | "capturePortrait" => state.can_capture_area,
        "tidyTodayTabs" => extra.can_tidy_tabs,
        "selectNextSpace" | "selectPreviousSpace" => state.spaces.len() > 1,
        "closeSplitPane"
        | "separateTabFromSplit"
        | "separateSplitView"
        | "toggleSplitOrientation"
        | "expandCurrentSplit" => state.in_split,
        "newIncognitoWindow" | "blankWindow" => !incognito || id == "blankWindow",
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_availability_follows_visible_sidebar_places_and_page_state() {
        let state = MenuState::default();
        for sidebar_items in [0, 1, 4, 8, 9] {
            let facts = Facts { sidebar_items, ..Default::default() };
            for place in 1..=8 {
                assert_eq!(available(&format!("goToSidebarItem{place}"), &state, &facts), sidebar_items >= place);
            }
            for id in ["selectNextTab", "selectPreviousTab", "goToLastSidebarItem"] {
                assert_eq!(available(id, &state, &facts), sidebar_items > 0);
            }
        }
        let loading = Facts { loading: true, can_go_forward: true, zoom: Some(500), ..Default::default() };
        for id in ["stopLoading", "goForward", "resetZoom", "zoomOut"] {
            assert!(available(id, &state, &loading));
            assert!(!available(id, &state, &Facts::default()));
        }
        assert!(!available("zoomIn", &state, &loading));
    }

    #[test]
    fn portrait_requires_a_capturable_page() {
        let mut state = MenuState::default();
        let facts = Facts::default();
        assert!(!available("capturePortrait", &state, &facts));
        state.can_capture_area = true;
        assert!(available("capturePortrait", &state, &facts));
    }

    #[test]
    fn restore_needs_a_stored_profile_and_a_regular_window() {
        let mut state = MenuState::default();
        let mut facts = Facts::default();
        assert!(!available("restoreData", &state, &facts));
        assert!(!available("toggleStayOnTop", &state, &facts));
        state.extra.can_restore_data = true;
        state.extra.can_stay_on_top = true;
        assert!(available("restoreData", &state, &facts));
        facts.incognito = true;
        assert!(!available("restoreData", &state, &facts));
        assert!(available("toggleStayOnTop", &state, &facts));
        facts.has_tab = true;
        assert_eq!(available("shareTab", &state, &facts), crate::platform::SHARES);
    }

    #[test]
    fn library_commands_follow_the_window_mode() {
        for (normal, incognito) in [(true, false), (false, false), (false, true)] {
            let mut state = MenuState::default();
            state.extra.supports_spaces = normal;
            state.extra.can_view_easels = normal;
            state.extra.can_view_boosts = normal;
            state.extra.can_view_downloads = !incognito;
            let facts = Facts { incognito, ..Default::default() };
            for id in ["viewLibrary", "viewMedia", "viewEasels", "viewBoosts"] {
                assert_eq!(available(id, &state, &facts), normal, "{id}");
            }
            assert_eq!(available("viewDownloads", &state, &facts), !incognito);
        }
    }

    #[test]
    fn bug_reports_have_a_searchable_menu_action() {
        for text in ["баг", "ошибке", "report a bug", "feedback", "bug report"] {
            let row = report_row(text).unwrap();
            assert!(shortcut_overrides::action(&row.id).is_some());
        }
        assert!(report_row("new tab").is_none());
        assert!(report_row("").is_none());
        assert!(report_row("a").is_none());
        assert!(report_row("отправить баг").is_some());
    }

    #[test]
    fn every_command_has_its_command_bar_entry() {
        assert_eq!(COMMANDS.len(), COMMAND_BAR.len());
        for (command, entry) in COMMANDS.iter().zip(COMMAND_BAR) {
            assert_eq!(command.0, entry.0);
        }
    }

    #[test]
    fn a_pane_badge_uses_the_platform_shortcut() {
        let key = settings::shortcuts::command_default("focusSplitPane2", "2", (1 << 18) | (1 << 17));
        let expected = if cfg!(target_os = "macos") { "⌃⇧2" } else { "Alt+Shift+2" };
        assert_eq!(shortcut_label(&key.key_equivalent, key.modifiers).as_deref(), Some(expected));
    }

    #[test]
    fn pin_tab_uses_its_assigned_shortcut_or_no_badge() {
        let id = "togglePinTab";
        let index = COMMANDS.iter().position(|(command, ..)| *command == id).unwrap();
        let (key, modifiers) = command_shortcut(index, &[]);
        let expected = if cfg!(target_os = "macos") { "⌘D" } else { "Ctrl+D" };
        assert_eq!(shortcut_label(&key, modifiers).as_deref(), Some(expected));
        let default = CoreShortcut { key_equivalent: key, modifiers };
        let cleared = CoreShortcut { key_equivalent: String::new(), modifiers: 0 };
        let (key, modifiers) = command_shortcut(index, &[(id.to_owned(), default, cleared)]);
        assert_eq!(shortcut_label(&key, modifiers), None);
    }

    #[test]
    fn a_switch_names_what_it_does_next() {
        let state = MenuState { shown_pinned: true, bookmarks_bar: false, ..Default::default() };
        assert_eq!(display_title("togglePinTab", &state).as_deref(), Some("Unpin Tab"));
        assert_eq!(display_title("toggleBookmarksBar", &state).as_deref(), Some("Show Bookmarks Bar"));
        assert_eq!(display_title("newTab", &state), None);
    }
}

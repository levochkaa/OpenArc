//! Commands of the Mac app's command list that no menu shows, which the command bar, recorded shortcuts and agents
//! run: Translate Page, Mute All Tabs and Unmute All Tabs, Show iPhone Tabs, and Add Split View on a side.

use std::time::Duration;

use gpui::{Context, Window};
use openarc_core::sync::model::CoreTabSplitOrientation;

use super::{BrowserWindow, library::LibrarySection};
use crate::session::SplitInsertion;

gpui::actions!(
    openarc,
    [
        TranslatePage,
        MuteAllTabs,
        UnmuteAllTabs,
        ShowMobileTabs,
        AddTopSplit,
        AddBottomSplit,
        AddLeftSplit,
        AddRightSplit
    ]
);

/// How long a translation may take before the page goes to the translator instead, as the Mac app waits.
const TRANSLATION_WAIT: Duration = Duration::from_secs(15);

impl BrowserWindow {
    /// The actions of this file, on the window's root.
    pub(super) fn list_command_actions(
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        use gpui::InteractiveElement as _;
        let split = |insertion, orientation| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.add_split_at(insertion, orientation, window, cx)
            }
        };
        let top = split(SplitInsertion::Before, CoreTabSplitOrientation::Vertical);
        let bottom = split(SplitInsertion::After, CoreTabSplitOrientation::Vertical);
        let left = split(SplitInsertion::Before, CoreTabSplitOrientation::Horizontal);
        let right = split(SplitInsertion::After, CoreTabSplitOrientation::Horizontal);
        root.on_action(cx.listener(Self::translate_page))
            .on_action(cx.listener(|this, _: &MuteAllTabs, _, cx| this.set_all_tabs_muted(true, cx)))
            .on_action(cx.listener(|this, _: &UnmuteAllTabs, _, cx| this.set_all_tabs_muted(false, cx)))
            .on_action(
                cx.listener(|this, _: &ShowMobileTabs, window, cx| {
                    this.open_library(LibrarySection::Mobile, window, cx)
                }),
            )
            .on_action(cx.listener(move |this, _: &AddTopSplit, window, cx| top(this, window, cx)))
            .on_action(cx.listener(move |this, _: &AddBottomSplit, window, cx| bottom(this, window, cx)))
            .on_action(cx.listener(move |this, _: &AddLeftSplit, window, cx| left(this, window, cx)))
            .on_action(cx.listener(move |this, _: &AddRightSplit, window, cx| right(this, window, cx)))
    }

    /// Whether any tab plays, or any is silenced: Mute All Tabs and Unmute All Tabs (`mutedTabSyncIDs`).
    pub(super) fn has_unmuted_tab(&self) -> bool {
        self.session.tabs().iter().any(|tab| !self.muted.contains(tab.id()))
    }

    pub(super) fn has_muted_tab(&self) -> bool {
        !self.muted.is_empty()
    }

    /// Mute All Tabs or Unmute All Tabs: every tab of the window, as `setAllTabsMuted`.
    fn set_all_tabs_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        let tabs: Vec<String> = self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect();
        for tab in tabs {
            self.set_tab_muted(&tab, muted, cx);
        }
    }

    /// Add Split View on a side: the command bar asks for the page, which goes before or after the shown one, a new
    /// Split View laid out as `orientation` (an existing one keeps its own), as `presentSplitViewCommandBar`.
    pub(super) fn add_split_at(
        &mut self,
        insertion: SplitInsertion,
        orientation: CoreTabSplitOrientation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(prompt) = self.split_prompt(insertion) else {
            self.show_page_tool_note(crate::ui::settings::t("browser.toast.cannot_add_pane"), cx);
            return;
        };
        let pair = self.vacant_split.take().is_some() || prompt.other_pane.is_some();
        self.pending_split_anchor = self.session.shown_tab().map(|tab| tab.id().to_owned());
        self.pending_split_place = Some(super::split::SplitPlace {
            insertion,
            orientation,
            other_pane: prompt.other_pane,
            pair_index: pair.then_some(prompt.placeholder_index as usize),
        });
        window.dispatch_action(Box::new(super::NewTab), cx);
    }

    /// Translate Page: the page in the person's language through the engine's translator, or the original again
    /// when it is translated; a page the engine can't translate, or one still untranslated after a while, opens in
    /// the web translator, as `translateCurrentPage`.
    fn translate_page(&mut self, _: &TranslatePage, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| (tab.id().to_owned(), tab.url().to_owned())) else {
            return;
        };
        let language = super::translation::target_language();
        let page = self.pages.get(&tab.0).map(|live| live.page);
        if let Some(page) = page {
            match self.engine.translation_state(page) {
                2 => {
                    self.translation_fallbacks.remove(&tab.0);
                    self.engine.revert_translation(page);
                    self.watch_translation(&tab.0, None, window, cx);
                    return;
                }
                1 => return,
                _ => {}
            }
        }
        match page.map(|page| self.engine.translate(page, &language)) {
            Some(2) => {}
            Some(1) => {
                self.watch_translation(&tab.0, Some(language.clone()), window, cx);
                self.translate_or_fall_back(tab, language, 2, cx)
            }
            _ => self.open_in_translator(&tab.0, &tab.1, &language, cx),
        }
    }

    /// After a while, a page the engine has not translated (still translating after `attempts` waits) opens in the
    /// web translator, unless it went to another page meanwhile.
    fn translate_or_fall_back(
        &mut self,
        tab: (String, String),
        language: String,
        attempts: u32,
        cx: &mut Context<Self>,
    ) {
        let id = tab.0.clone();
        let fallback = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TRANSLATION_WAIT).await;
            this.update(cx, |this, cx| {
                if this.session.tab(&tab.0).is_none_or(|current| current.url() != tab.1) {
                    return;
                }
                let state = this.pages.get(&tab.0).map_or(0, |live| this.engine.translation_state(live.page));
                match state {
                    2 => {}
                    1 if attempts > 1 => this.translate_or_fall_back(tab, language, attempts - 1, cx),
                    _ => {
                        this.translation_watches.remove(&tab.0);
                        if this.session.shown_tab().is_some_and(|shown| shown.id() == tab.0) {
                            let name = openarc_core::translation::language_display_name(language.clone());
                            this.show_page_tool_note(
                                crate::ui::settings::tf("browser.toast.translation_error", &[&name]),
                                cx,
                            );
                        }
                        this.open_in_translator(&tab.0, &tab.1, &language, cx);
                    }
                }
            })
            .ok();
        });
        self.translation_fallbacks.insert(id, fallback);
    }

    fn open_in_translator(&mut self, tab: &str, url: &str, language: &str, cx: &mut Context<Self>) {
        let Some(translated) = openarc_core::web::links::translated_page_url(url.to_owned(), language.to_owned())
        else {
            return;
        };
        self.session.set_url(tab, &translated);
        if let Some(live) = self.pages.get(tab) {
            self.engine.load(live.page, &translated);
        }
        self.schedule_save(cx);
        cx.notify();
    }
}

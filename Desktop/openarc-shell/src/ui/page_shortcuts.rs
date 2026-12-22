//! Page windows on Windows and Linux have their own keyboard paths. Resolve the bindings GPUI installs in
//! the same order, including removals, then replace the engine's list for all windows at once.

use std::collections::{HashMap, HashSet};

use gpui::{Action, App, Global, KeyBinding, Keystroke, NoAction, Window};

use super::standard_keys::Keep;
use crate::engine::PageEngine;

/// A page gets the first chance to undo its own edits. Only the main browser
/// window has an undo stack to consult when the page leaves the key alone.
pub(super) fn return_unhandled_menu_key(binding: &KeyBinding) -> bool {
    let action = binding.action();
    let name = action.name();
    action.as_any().is::<super::text_services::Undo>()
        || action.as_any().is::<super::text_services::Redo>()
        || (!name.starts_with("text_services::") && !name.starts_with("text_input::"))
}

pub(super) fn history_direction(id: u32, cx: &App) -> Option<bool> {
    let keys = cx.try_global::<PageShortcuts>()?;
    if keys.is_bound_to::<super::text_services::Undo>(id) {
        Some(false)
    } else {
        keys.is_bound_to::<super::text_services::Redo>(id).then_some(true)
    }
}

/// All native page windows share one engine key map. Only the owner of a shortcut event
/// knows whether its page belongs to Peek, a little window or a regular browser tab.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(super) enum Panel {
    Peek,
    Small,
}

impl Panel {
    pub(super) fn dispatch(self, id: u32, window: &mut Window, cx: &mut App) {
        if let Some(keys) = cx.try_global::<PageShortcuts>()
            && let Some(action) = keys.panel_actions.get(&(self, id))
        {
            window.dispatch_action(action.boxed_clone(), cx);
        } else if history_direction(id, cx).is_none() {
            super::window::dispatch_reserved_key(id, window, cx);
        }
    }
}

#[derive(Default)]
pub(super) struct PageShortcuts {
    // Engines before version 14 keep the first id for a key. A queued key must never run a different key's action.
    ids: HashMap<Keystroke, u32>,
    actions: HashMap<u32, Box<dyn Action>>,
    panel_actions: HashMap<(Panel, u32), Box<dyn Action>>,
    reserved: Vec<(Keystroke, u32)>,
    unhandled: Vec<(Keystroke, u32)>,
}

impl Global for PageShortcuts {}

impl PageShortcuts {
    /// Each binding and whether the page sees it first. Context-specific bindings stay in the shell.
    pub(super) fn replace(&mut self, bindings: Vec<(KeyBinding, Keep)>) {
        self.actions.clear();
        self.panel_actions.clear();
        self.reserved.clear();
        self.unhandled.clear();
        let mut seen = HashSet::new();
        for (binding, keep) in bindings.into_iter().rev() {
            let [stroke] = binding.keystrokes() else { continue };
            let key = stroke.inner();
            if binding.predicate().is_some() || !seen.insert(key.clone()) {
                continue;
            }
            // NoAction masks all earlier bindings for this key, including the old default.
            if binding.action().as_any().is::<NoAction>() {
                continue;
            }
            let next = self.ids.len() as u32;
            let id = *self.ids.entry(key.clone()).or_insert(next);
            self.actions.insert(id, binding.action().boxed_clone());
            let keys = if keep == Keep::Reserved { &mut self.reserved } else { &mut self.unhandled };
            keys.push((key.clone(), id));
        }
    }

    /// Reuse the browser's shortcut id without replacing its action (e.g. Ctrl+Shift+O
    /// starts a chat in regular tabs). A panel-only key reaches the page first.
    pub(super) fn add_panels(&mut self, primary: &str, overrides: &[KeyBinding]) {
        let mut taken: HashSet<_> = self.reserved.iter().chain(&self.unhandled).map(|(_, id)| *id).collect();
        for (panel, bindings) in [
            (Panel::Peek, super::peek::key_bindings(primary)),
            (Panel::Small, super::small_window::page_bindings(primary)),
        ] {
            for binding in bindings {
                let [stroke] = binding.keystrokes() else { continue };
                if overrides.iter().any(|item| item.keystrokes() == binding.keystrokes()) {
                    continue;
                }
                let next = self.ids.len() as u32;
                let id = *self.ids.entry(stroke.inner().clone()).or_insert(next);
                if taken.insert(id) {
                    self.unhandled.push((stroke.inner().clone(), id));
                }
                self.panel_actions.insert((panel, id), binding.action().boxed_clone());
            }
        }
    }

    /// An installed site runs alone. Reserve only the commands its window handles, leaving
    /// other browser shortcuts to the site. Keep IDs stable when a contextual binding wins.
    pub(super) fn restrict_to_web_app(&mut self, primary: &str, overrides: &[KeyBinding]) {
        self.panel_actions.clear();
        self.actions.retain(|_, action| super::web_app::handles_page_key(action.as_ref()));
        for binding in super::web_app::key_bindings(primary) {
            let [stroke] = binding.keystrokes() else { continue };
            if overrides.iter().any(|item| item.keystrokes() == binding.keystrokes()) {
                continue;
            }
            let next = self.ids.len() as u32;
            let id = *self.ids.entry(stroke.inner().clone()).or_insert(next);
            self.actions.insert(id, binding.action().boxed_clone());
        }
        self.unhandled.clear();
        self.reserved = self
            .ids
            .iter()
            .filter(|(_, id)| self.actions.contains_key(*id))
            .map(|(key, id)| (key.clone(), *id))
            .collect();
    }

    pub(super) fn install(&self, engine: &dyn PageEngine) {
        engine.replace_page_shortcuts(&self.reserved, &self.unhandled);
    }

    pub(super) fn action(&self, id: u32) -> Option<Box<dyn Action>> {
        self.actions.get(&id).map(|action| action.boxed_clone())
    }

    /// Popup dismissal follows the physical shortcut, independent of the tab action bound to it.
    pub(super) fn is_plain_escape(&self, id: u32) -> bool {
        self.reserved
            .iter()
            .chain(&self.unhandled)
            .any(|(key, assigned)| *assigned == id && key.key == "escape" && !key.modifiers.modified())
    }

    pub(super) fn is_bound_to<T: Action>(&self, id: u32) -> bool {
        self.actions.get(&id).is_some_and(|action| action.as_any().is::<T>())
    }
}

#[cfg(test)]
mod tests {
    use gpui::Keymap;

    use super::*;
    use crate::ui::window::{GoToSidebarItem, SelectSpace, ViewDownloads};

    #[test]
    fn page_editing_precedes_browser_undo_and_an_override_still_wins() {
        use crate::ui::{app_menu, text_services};

        let mut keys = PageShortcuts::default();
        let mut bindings: Vec<_> = app_menu::key_bindings("ctrl")
            .into_iter()
            .filter(return_unhandled_menu_key)
            .map(|key| (key, Keep::Unhandled))
            .collect();
        keys.replace(bindings.clone());
        let undo = keys.ids[&Keystroke::parse("ctrl-z").unwrap()];
        let redo = keys.ids[&Keystroke::parse("ctrl-shift-z").unwrap()];
        assert!(keys.is_bound_to::<text_services::Undo>(undo));
        assert!(keys.is_bound_to::<text_services::Redo>(redo));
        assert!(keys.reserved.is_empty());
        assert!(!keys.actions.values().any(|action| action.as_any().is::<text_services::Bold>()));
        bindings.push((KeyBinding::new("ctrl-z", ViewDownloads, None), Keep::Reserved));
        keys.replace(bindings);
        assert!(keys.is_bound_to::<ViewDownloads>(undo));
        assert!(keys.unhandled.iter().all(|(_, id)| *id != undo));
        keys.restrict_to_web_app("ctrl", &[]);
        assert!(keys.action(redo).is_none());
    }

    #[test]
    fn popup_escape_matches_only_the_current_unmodified_page_key() {
        let mut page = PageShortcuts::default();
        let plain = KeyBinding::new("escape", ViewDownloads, None);
        let shifted = KeyBinding::new("shift-escape", ViewDownloads, None);
        page.replace(vec![(plain, Keep::PageOnly), (shifted, Keep::Reserved)]);
        let escape = page.ids[&Keystroke::parse("escape").unwrap()];
        assert!(page.is_plain_escape(escape));
        assert!(!page.is_plain_escape(page.ids[&Keystroke::parse("shift-escape").unwrap()]));
        page.replace(vec![]);
        assert!(!page.is_plain_escape(escape));
    }

    #[test]
    fn installed_site_only_reserves_its_own_commands() {
        use crate::ui::{web_app::PrintWebAppPage, window::CloseTab};

        let mut keys = PageShortcuts::default();
        let close = KeyBinding::new("ctrl-w", CloseTab, None);
        let outside = KeyBinding::new("ctrl-b", ViewDownloads, None);
        let print = KeyBinding::new("ctrl-p", ViewDownloads, None);
        keys.replace(vec![(close, Keep::Reserved), (outside, Keep::Reserved), (print.clone(), Keep::Unhandled)]);
        keys.add_panels("ctrl", &[]);
        let id = |s: &'static str| keys.ids[&Keystroke::parse(s).unwrap()];
        let (w, b, p) = (id("ctrl-w"), id("ctrl-b"), id("ctrl-p"));
        keys.restrict_to_web_app("ctrl", &[]);
        assert!(keys.is_bound_to::<CloseTab>(w));
        assert!(keys.is_bound_to::<PrintWebAppPage>(p));
        assert!(keys.action(b).is_none());
        assert!(keys.unhandled.is_empty() && keys.panel_actions.is_empty());
        assert_eq!(keys.reserved.iter().filter(|(_, key)| *key == w).count(), 1);
        assert!(keys.reserved.iter().all(|(_, key)| *key != b));
        keys.replace(vec![(print.clone(), Keep::Reserved)]);
        keys.restrict_to_web_app("ctrl", &[print]);
        assert!(keys.action(p).is_none());
        assert!(keys.reserved.iter().all(|(_, key)| *key != p && *key != w));
    }

    #[test]
    fn native_panel_shortcuts_use_the_owner_and_keep_regular_tab_actions() {
        use crate::ui::{peek, small_window};

        let mut page = PageShortcuts::default();
        let global = KeyBinding::new("ctrl-shift-o", ViewDownloads, None);
        page.replace(vec![(global, Keep::Unhandled)]);
        page.add_panels("ctrl", &[]);
        let open = page.ids[&Keystroke::parse("ctrl-o").unwrap()];
        assert!(page.action(open).is_none());
        assert_eq!(page.unhandled.iter().filter(|(_, id)| *id == open).count(), 1);
        assert!(page.panel_actions[&(Panel::Peek, open)].as_any().is::<peek::OpenPeekInTab>());
        assert!(page.panel_actions[&(Panel::Small, open)].as_any().is::<small_window::OpenSmallWindowInTab>());
        let picker = page.ids[&Keystroke::parse("ctrl-shift-o").unwrap()];
        assert!(page.is_bound_to::<ViewDownloads>(picker));
        assert!(page.panel_actions[&(Panel::Peek, picker)].as_any().is::<peek::ShowPeekSpaces>());
        assert!(page.panel_actions[&(Panel::Small, picker)].as_any().is::<small_window::ShowSmallWindowSpaces>());
        assert!(!page.ids.contains_key(&Keystroke::parse("down").unwrap()));

        let custom = KeyBinding::new("ctrl-o", ViewDownloads, None);
        page.replace(vec![(custom.clone(), Keep::Reserved)]);
        page.add_panels("ctrl", &[custom]);
        assert!(page.is_bound_to::<ViewDownloads>(open));
        assert!(!page.panel_actions.contains_key(&(Panel::Small, open)));
        assert!(!page.panel_actions.contains_key(&(Panel::Peek, open)));
    }

    #[test]
    fn primary_two_selects_the_second_tab_in_either_space_with_either_focus() {
        use crate::ui::{settings::shortcuts, window};

        let mut session = crate::session::Session::new(None);
        for i in 0..2 {
            if i == 1 {
                session.create_space("Home", None, None).unwrap();
            }
            for j in 0..3 {
                session.open_page_tab(&format!("https://example.test/{i}/{j}"), true);
            }
        }
        let spaces: Vec<_> = session.spaces().iter().map(|s| (s.id.clone(), s.title.clone())).collect();
        shortcuts::set_spaces(spaces.clone());
        let primary = crate::ui::primary_modifier();
        let mut bindings = window::key_bindings(primary);
        for (space, shortcut) in shortcuts::resolve_space_shortcuts(Vec::new()) {
            if let Some(keys) = crate::ui::shortcut_overrides::keystroke(&shortcut) {
                bindings.push(KeyBinding::new(crate::ui::keys(keys), SelectSpace(space), None));
            }
        }
        shortcuts::set_spaces(Vec::new());
        let shell = Keymap::new(bindings.clone());
        let mut page = PageShortcuts::default();
        page.replace(bindings.into_iter().map(|binding| (binding, Keep::Reserved)).collect());
        #[cfg(target_os = "macos")]
        {
            let control = Keystroke::parse("ctrl-2").unwrap();
            let (matches, _) = shell.bindings_for_input(&[control], &[]);
            assert!(matches[0].action().partial_eq(&SelectSpace(spaces[1].0.clone())));
        }
        let key = Keystroke::parse(crate::ui::keys(format!("{primary}-2"))).unwrap();
        let (_, id) = page.reserved.iter().find(|(stroke, _)| stroke == &key).unwrap();
        let page_action = page.action(*id).unwrap();
        let shell_action = shell.bindings_for_input(&[key], &[]).0[0].action().boxed_clone();
        for (space, _) in spaces {
            session.select_space(&space);
            let tabs = session.sidebar_item_tabs();
            assert_eq!(tabs.len(), 3);
            for action in [&shell_action, &page_action] {
                session.select_tab(&tabs[0]);
                let item = action.as_any().downcast_ref::<GoToSidebarItem>().unwrap();
                session.select_tab(&tabs[item.0.unwrap()]);
                assert_eq!(session.selected_space().id, space);
                assert_eq!(session.shown_tab().unwrap().id(), tabs[1]);
            }
        }
    }

    #[test]
    fn a_closing_page_recognizes_only_the_current_restore_shortcut() {
        use crate::ui::window::menu_commands::RestoreLastClosedTab;

        let mut page = PageShortcuts::default();
        page.replace(vec![(KeyBinding::new("ctrl-shift-t", RestoreLastClosedTab, None), Keep::Reserved)]);
        let id = page.reserved[0].1;
        assert!(page.is_bound_to::<RestoreLastClosedTab>(id));
        page.replace(vec![(KeyBinding::new("ctrl-shift-t", ViewDownloads, None), Keep::Reserved)]);
        assert!(!page.is_bound_to::<RestoreLastClosedTab>(id));
        page.replace(Vec::new());
        assert!(!page.is_bound_to::<RestoreLastClosedTab>(id));
    }

    #[test]
    fn page_and_shell_follow_the_last_binding_and_release_the_old_key() {
        let mut page = PageShortcuts::default();
        let downloads = KeyBinding::new("ctrl-j", ViewDownloads, None);
        page.replace(vec![(downloads.clone(), Keep::Unhandled)]);
        let old = page.unhandled[0].1;
        assert!(page.action(old).unwrap().as_any().is::<ViewDownloads>());
        let keys = vec![
            (downloads, Keep::Unhandled),
            (KeyBinding::new("ctrl-j", NoAction, None), Keep::Reserved),
            (KeyBinding::new("ctrl-k", ViewDownloads, None), Keep::Reserved),
            (KeyBinding::new("ctrl-k", SelectSpace("other".into()), Some("Editor")), Keep::Reserved),
        ];
        let shell = Keymap::new(keys.iter().map(|(binding, _)| binding.clone()).collect());
        page.replace(keys);
        assert!(page.action(old).is_none());
        assert!(page.unhandled.is_empty());
        assert!(shell.bindings_for_input(&[Keystroke::parse("ctrl-j").unwrap()], &[]).0.is_empty());
        let key = Keystroke::parse("ctrl-k").unwrap();
        assert_eq!(page.reserved.len(), 1);
        assert_eq!(page.reserved[0].0, key);
        let action = page.action(page.reserved[0].1).unwrap();
        assert!(action.partial_eq(shell.bindings_for_input(&[key], &[]).0[0].action()));
        assert!(action.as_any().is::<ViewDownloads>());

        // After another command takes Ctrl+J, even an engine that kept the original id routes it correctly.
        page.replace(vec![
            (KeyBinding::new("ctrl-j", NoAction, None), Keep::Reserved),
            (KeyBinding::new("ctrl-j", GoToSidebarItem(Some(1)), None), Keep::Reserved),
        ]);
        assert!(page.action(old).unwrap().partial_eq(&GoToSidebarItem(Some(1))));
        assert_eq!(page.reserved.len(), 1);
        page.replace(Vec::new());
        assert!(page.reserved.is_empty());
        assert!(page.action(old).is_none());
    }
}

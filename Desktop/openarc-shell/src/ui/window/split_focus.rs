//! Keyboard focus follows the split's pane order, including panes hidden while one is expanded.

use crate::session::{Session, TabId};

#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub(crate) enum FocusSplitPane {
    Index(usize),
    Next,
    Previous,
}

impl FocusSplitPane {
    pub(crate) fn for_command(command: &str) -> Option<Self> {
        Some(match command {
            "focusSplitPane1" => Self::Index(0),
            "focusSplitPane2" => Self::Index(1),
            "focusSplitPane3" => Self::Index(2),
            "focusSplitPane4" => Self::Index(3),
            "focusNextSplitPane" => Self::Next,
            "focusPreviousSplitPane" => Self::Previous,
            _ => return None,
        })
    }

    pub(super) fn bindings() -> Vec<gpui::KeyBinding> {
        crate::ui::settings::shortcut_catalog::COMMANDS
            .iter()
            .filter_map(|(id, _, _, key, modifiers)| {
                let action = Self::for_command(id)?;
                let shortcut = crate::ui::settings::shortcuts::command_default(id, key, *modifiers);
                let keys = crate::ui::shortcut_overrides::keystroke(&shortcut)?;
                Some(gpui::KeyBinding::new(crate::ui::keys(keys), action, None))
            })
            .collect()
    }

    pub(super) fn target(self, session: &Session) -> Option<TabId> {
        let current = session.shown_tab()?.id();
        let panes = session.split_group_of(current)?.tab_ids;
        let count = panes.len();
        let from = panes.iter().position(|id| id == current)?;
        let to = match self {
            Self::Index(index) => index,
            Self::Next => (from + 1) % count,
            Self::Previous => (from + count - 1) % count,
        };
        panes.get(to).filter(|_| from != to).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_pane_keys_match_their_commands_and_leave_capture_and_tab_keys_alone() {
        use crate::ui::{settings::shortcut_catalog::COMMANDS, shortcut_overrides};

        let bindings = FocusSplitPane::bindings();
        assert_eq!(bindings.len(), 6);
        let mut keys = std::collections::HashSet::new();
        for (id, _, _, key, _) in COMMANDS {
            let Some(action) = FocusSplitPane::for_command(id) else { continue };
            let bound = bindings.iter().find(|binding| binding.action().partial_eq(&action)).unwrap();
            let stroke = bound.keystrokes()[0].inner();
            assert_eq!(&stroke.key, key);
            assert!(stroke.modifiers.shift);
            assert_eq!(stroke.modifiers.control, cfg!(target_os = "macos"));
            assert_eq!(stroke.modifiers.alt, !cfg!(target_os = "macos"));
            assert!(keys.insert(stroke.clone()));
            assert!(shortcut_overrides::action(id).unwrap().partial_eq(&action));
        }
    }

    #[test]
    fn pane_shortcuts_follow_the_split_order_and_wrap() {
        use FocusSplitPane::*;
        let mut session = Session::new(None);
        let tabs: Vec<_> = (0..4).map(|i| session.open_page_tab(&format!("https://example.test/{i}"), true)).collect();
        assert_eq!(Next.target(&session), None);
        session.open_in_split(&tabs[1], &tabs[0]).unwrap();
        assert_eq!(Index(2).target(&session), None);
        for tab in &tabs[2..] {
            session.open_in_split(tab, &tabs[0]).unwrap();
        }
        session.select_tab(&tabs[0]);
        assert_eq!(Previous.target(&session), Some(tabs[3].clone()));
        assert_eq!(Index(0).target(&session), None);
        for (index, tab) in tabs.iter().enumerate() {
            session.select_tab(&tabs[(index + 3) % 4]);
            assert_eq!(Index(index).target(&session).as_ref(), Some(tab));
            assert_eq!(Next.target(&session).as_ref(), Some(tab));
        }
    }
}

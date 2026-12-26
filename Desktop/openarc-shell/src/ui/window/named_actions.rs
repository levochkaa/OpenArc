//! The command bar's actions on things by name, as the Mac app's `BrowserChromeModel+CommandActions` lists and does
//! them: Focus on a Space, Move the tab to Today or Pinned in one, Pin it to a folder, Open a folder, Run an
//! extension or one of its commands, Undo or Redo the named step, Open a pane of Settings. The Rust core
//! (`command_actions`) decides which the window can do and finds and ranks them by the typed text.

use gpui::{Context, Window};
use openarc_core::{
    command_actions::{
        CoreNamedAction, CoreNamedActionContext, CoreNamedActionKind, CoreNamedActionTitles, CoreNamedExtension,
        CoreNamedExtensionCommand, CoreNamedFolder, CoreNamedPane, CoreNamedSpace, CoreNamedTab, named_actions,
    },
    sidebar::{CoreSidebarContainer, CoreSidebarSection},
};

use super::BrowserWindow;
use crate::ui::settings::{
    self,
    strings::{t, tf},
};

fn titles() -> CoreNamedActionTitles {
    let core = |key: &str| t(key).replace("%@", "{}");
    CoreNamedActionTitles {
        go_to_space: core("browser.command_bar.action.go_to_space"),
        move_to_today: core("browser.command_bar.action.move_to_today"),
        move_to_pinned: core("browser.command_bar.action.move_to_pinned"),
        pin_to_folder: core("browser.command_bar.action.pin_to_folder"),
        open_folder: core("browser.command_bar.action.open_folder"),
        run_extension: core("browser.command_bar.action.run_extension"),
        undo: core("browser.command_bar.action.undo"),
        redo: core("browser.command_bar.action.redo"),
        open_settings_pane: core("browser.command_bar.action.open_settings_pane"),
    }
}

/// The tile's symbol for an action, as the Mac app's rows show it.
pub(crate) fn symbol(kind: CoreNamedActionKind) -> &'static str {
    match kind {
        CoreNamedActionKind::GoToSpace => "arrow.right",
        CoreNamedActionKind::MoveToToday => "safari",
        CoreNamedActionKind::PinTab | CoreNamedActionKind::MoveToPinned | CoreNamedActionKind::PinToFolder => "pin",
        CoreNamedActionKind::OpenFolder => "folder",
        CoreNamedActionKind::RunExtension | CoreNamedActionKind::ExtensionCommand => "puzzlepiece.extension",
        CoreNamedActionKind::Undo => "arrow.uturn.backward",
        CoreNamedActionKind::Redo => "arrow.uturn.forward",
        CoreNamedActionKind::OpenSettingsPane => "gearshape",
    }
}

impl BrowserWindow {
    /// What the core needs to know of this window.
    fn named_action_context(&self) -> CoreNamedActionContext {
        // A window of Spaces: not an incognito or Blank Window.
        let spaces = !self.is_incognito() && !self.windows.blank;
        let tab = self.session.shown_tab().filter(|tab| spaces && !tab.is_favorite()).map(|tab| CoreNamedTab {
            space_id: tab.space_id().to_owned(),
            pinned: tab.is_pinned(),
            folder_id: tab.record.pinned_folder_id.clone(),
        });
        let name = |key: Option<&'static str>| key.map(t);
        CoreNamedActionContext {
            spaces: if spaces {
                self.session
                    .spaces()
                    .iter()
                    .map(|space| CoreNamedSpace {
                        id: space.id.clone(),
                        name: space.title.clone(),
                        icon: space.system_image_name.clone(),
                    })
                    .collect()
            } else {
                Vec::new()
            },
            selected_space_id: Some(self.session.selected_space().id.clone()),
            tab,
            folders: if spaces {
                self.session
                    .folders
                    .iter()
                    .map(|folder| CoreNamedFolder {
                        id: folder.id.clone(),
                        name: folder.title.clone(),
                        space_id: folder.space_id.clone(),
                    })
                    .collect()
            } else {
                Vec::new()
            },
            extensions: self
                .extensions
                .iter()
                .filter(|extension| {
                    extension.enabled
                        && !self.is_incognito()
                        && self
                            .session
                            .shown_tab()
                            .is_none_or(|tab| tab.is_favorite() || self.session.space_profile(tab.space_id()).is_none())
                })
                .map(|extension| CoreNamedExtension {
                    id: extension.id.clone(),
                    name: extension.name.clone(),
                    commands: extension
                        .commands
                        .iter()
                        .map(|(name, description)| CoreNamedExtensionCommand {
                            name: name.clone(),
                            title: description.clone(),
                        })
                        .collect(),
                })
                .collect(),
            undo_name: name(self.session.undo_name(false)),
            redo_name: name(self.session.undo_name(true)),
            panes: settings::Pane::available()
                .into_iter()
                .map(|pane| CoreNamedPane { id: pane.id().to_owned(), name: pane.title() })
                .collect(),
            titles: titles(),
        }
    }

    /// The actions the typed text finds, at most `maximum`; those that name their thing first.
    pub(super) fn named_action_rows(&self, query: &str, maximum: usize) -> Vec<CoreNamedAction> {
        let mut actions = named_actions(query, &self.named_action_context(), maximum);
        actions.retain(|action| action.kind != CoreNamedActionKind::PinTab || self.can_pin_here(&action.target));
        actions
    }

    // Check the live tab again on Return. The toggle must never unpin a tab or act in another Space.
    fn can_pin_here(&self, space: &str) -> bool {
        !self.windows.blank
            && !self.is_incognito()
            && self.session.selected_space().id == space
            && self.session.shown_tab().is_some_and(|tab| {
                tab.space_id() == space
                    && !tab.is_favorite()
                    && !tab.is_pinned()
                    && tab.record.pinned_folder_id.is_none()
            })
            && crate::ui::shortcut_overrides::action("togglePinTab").is_some()
    }

    /// Does what a named action's row says.
    pub(super) fn perform_named_action(
        &mut self,
        action: CoreNamedAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let container = match action.kind {
            CoreNamedActionKind::GoToSpace => {
                self.select_space(&action.target, window, cx);
                return;
            }
            CoreNamedActionKind::PinTab => {
                if let Some(tab) = shown
                    && self.can_pin_here(&action.target)
                {
                    self.agent_toggle_pin(&tab, window, cx);
                }
                return;
            }
            CoreNamedActionKind::MoveToToday | CoreNamedActionKind::MoveToPinned => {
                let section = if action.kind == CoreNamedActionKind::MoveToToday {
                    CoreSidebarSection::Temporary
                } else {
                    CoreSidebarSection::SpacePinned
                };
                CoreSidebarContainer { section, space_id: Some(action.target), folder_id: None }
            }
            CoreNamedActionKind::PinToFolder => {
                let space = self
                    .session
                    .folders
                    .iter()
                    .find(|folder| folder.id == action.target)
                    .map(|folder| folder.space_id.clone());
                CoreSidebarContainer {
                    section: CoreSidebarSection::SpacePinned,
                    space_id: space,
                    folder_id: Some(action.target),
                }
            }
            CoreNamedActionKind::OpenFolder => {
                self.view_restored_folder(&action.target, window, cx);
                return;
            }
            CoreNamedActionKind::RunExtension => {
                self.open_extension(&action.target, window, cx);
                return;
            }
            CoreNamedActionKind::ExtensionCommand => {
                if let (Some(command), Some(profile)) =
                    (action.argument.as_deref(), crate::profiles::directory(&self.session.shown_page_profile()))
                {
                    self.engine.run_extension_command(&profile, &action.target, command);
                }
                return;
            }
            CoreNamedActionKind::Undo | CoreNamedActionKind::Redo => {
                let redo = action.kind == CoreNamedActionKind::Redo;
                if self.session.undo_name(redo).map(t).as_deref() == Some(action.name.as_str()) {
                    self.undo_browser_step(redo, window, cx);
                }
                return;
            }
            CoreNamedActionKind::OpenSettingsPane => {
                settings::open_named(&action.target, cx);
                return;
            }
        };
        let Some(tab) = shown else { return };
        let Some(target) = container.space_id.as_deref() else { return };
        let Some(space) = self.session.spaces().iter().find(|s| s.id == target) else { return };
        let Some(source) = self.session.tab(&tab).map(|tab| tab.space_id().to_owned()) else { return };
        let from = self.session.space_profile(&source);
        let to = self.session.space_profile(target);
        if from == to || !openarc_native::defaults_bool(super::CONFIRMS_PROFILE_MOVES, true) {
            self.move_named_tab(&tab, container, window, cx);
            return;
        }
        let panes = self.session.split_panes(&tab);
        let key = if panes.len() == 1 { "tab" } else { "tabs" };
        let title = tf(&format!("browser.profile_move.{key}_title"), &[&space.title]);
        let message = tf(&format!("browser.profile_move.{key}_message"), &[&space.title]);
        cx.spawn_in(window, async move |this, cx| {
            let question = openarc_native::Confirmation {
                title: &title,
                message: &message,
                confirm: &t("browser.profile_move.tabs_confirm"),
                cancel: &t("browser.profile_move.cancel"),
                suppression: Some(&t("browser.profile_move.dont_ask")),
            };
            let (confirmed, suppressed) = crate::ui::dialogs::confirm(cx, &question).await;
            if !confirmed {
                return;
            }
            if suppressed {
                openarc_native::set_defaults_bool(super::CONFIRMS_PROFILE_MOVES, false);
            }
            this.update_in(cx, |this, window, cx| {
                let Some(target) = container.space_id.as_deref() else { return };
                if this.session.shown_tab().is_some_and(|current| current.id() == tab && current.space_id() == source)
                    && this.session.split_panes(&tab) == panes
                    && this.session.space_profile(&source) == from
                    && this.session.space_profile(target) == to
                {
                    this.move_named_tab(&tab, container, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn view_restored_folder(&mut self, folder_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.session.folders.iter().find(|folder| folder.id == folder_id).map(|f| f.space_id.clone())
        else {
            return;
        };
        if self.session.selected_space().id != space {
            self.select_space(&space, window, cx);
        }
        if self.session.selected_space().is_pinned_section_collapsed {
            self.session.toggle_pinned_section(&space);
        }
        self.session.open_folder(folder_id);
        if !self.sidebar_docked() {
            self.hover_sidebar_task = None;
            self.hover_sidebar.set(1., crate::ui::motion::Curve::FLOATING_SIDEBAR);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    fn move_named_tab(
        &mut self,
        tab: &str,
        container: CoreSidebarContainer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.session.tab_profiles();
        let previous = self.pin_location(tab);
        if self.session.move_tab_to_top(tab, container) {
            self.note_pin_change(tab, previous, cx);
            self.unload_changed_profiles(&before);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    pub(super) fn unload_changed_profiles(
        &mut self,
        before: &std::collections::HashMap<String, Option<String>>,
    ) -> bool {
        let changed = self.session.changed_profiles(before);
        for tab in &changed {
            self.unload_page(tab);
            self.tab_media.forget(tab);
        }
        !changed.is_empty()
    }
}

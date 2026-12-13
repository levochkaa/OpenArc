//! The command bar's actions on things by name: Focus on a Space, Move the tab to Today or Pinned in a Space, Pin it
//! to a folder, Open a folder, Run an extension or one of its commands, Undo or Redo the named step,
//! Open a pane of Settings. The platform names the things and words the titles; the core decides which actions the
//! window can do now, finds them by the typed text and ranks them, so every interface lists the same rows.

use crate::fasthash::{FastMap, FastSet};
use crate::search::words;
use crate::sync::text::has_prefix;

/// A named action's row address in the command bar's list, followed by its place in the platform's list.
pub const ROW_PREFIX: &str = "openarc-named-action:";

/// What a named action does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreNamedActionKind {
    /// The Space shows ("Focus on").
    GoToSpace,
    /// The tab goes to the Space's Today (its temporary tabs).
    MoveToToday,
    /// The tab goes to the Space's pinned tabs.
    MoveToPinned,
    PinToFolder,
    OpenFolder,
    /// The extension's toolbar action, as a click on its button.
    RunExtension,
    /// One of the extension's named commands (`commands` in its manifest).
    ExtensionCommand,
    Undo,
    Redo,
    OpenSettingsPane,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedSpace {
    pub id: String,
    pub name: String,
    /// Its symbol or emoji (`emoji:…`), which its row's chip shows before its name.
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedFolder {
    pub id: String,
    pub name: String,
    pub space_id: String,
}

/// The tab the move and pin actions work on: the one shown.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedTab {
    pub space_id: String,
    pub pinned: bool,
    pub folder_id: Option<String>,
}

/// An installed, enabled extension, with its commands that can run from the bar.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedExtension {
    pub id: String,
    pub name: String,
    pub commands: Vec<CoreNamedExtensionCommand>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedExtensionCommand {
    pub name: String,
    /// Its description in the manifest, which the row shows.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedPane {
    pub id: String,
    pub name: String,
}

/// The rows' words in the interface's language; `{}` stands for the thing's name.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedActionTitles {
    pub go_to_space: String,
    pub move_to_today: String,
    pub move_to_pinned: String,
    pub pin_to_folder: String,
    pub open_folder: String,
    pub run_extension: String,
    pub undo: String,
    pub redo: String,
    pub open_settings_pane: String,
}

/// What the window has and can do now.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedActionContext {
    /// The window's Spaces, in the sidebar's order; none where the window has no Spaces.
    pub spaces: Vec<CoreNamedSpace>,
    pub selected_space_id: Option<String>,
    /// The shown tab, when it can move (not a Favorite, not in an incognito window).
    pub tab: Option<CoreNamedTab>,
    pub folders: Vec<CoreNamedFolder>,
    pub extensions: Vec<CoreNamedExtension>,
    /// The steps Undo and Redo would take, by name.
    pub undo_name: Option<String>,
    pub redo_name: Option<String>,
    pub panes: Vec<CoreNamedPane>,
    pub titles: CoreNamedActionTitles,
}

/// A row the typed text finds.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNamedAction {
    pub kind: CoreNamedActionKind,
    /// The Space's, folder's, extension's or pane's id; empty for Undo and Redo.
    pub target: String,
    /// An extension command's name.
    pub argument: Option<String>,
    pub title: String,
    /// A Space's actions show its name in a chip with its icon after `label`, the title's words before the name
    /// ("Focus on", "Move to Today in"); others show `title` alone.
    pub label: String,
    pub chip_icon: Option<String>,
    /// The thing's name.
    pub name: String,
    /// Shown after the title: the Space of a folder elsewhere, the extension of a command.
    pub detail: Option<String>,
    /// The text names the thing itself, not only the action's verb: such rows come before the app's commands.
    pub names_target: bool,
}

fn titled(template: &str, name: &str) -> String {
    if template.contains("{}") { template.replacen("{}", name, 1) } else { format!("{template} {name}") }
}

/// The template's words before the name.
fn label(template: &str) -> String {
    template.split("{}").next().unwrap_or(template).trim().to_owned()
}

struct Candidate {
    action: CoreNamedAction,
    /// Found only when a typed word starts one of these (Move to Pinned in a Space needs "pin…"); none: any.
    verb_words: Vec<String>,
}

/// Every action the window can do now, in the order the list prefers among equals.
fn candidates(context: &CoreNamedActionContext) -> Vec<Candidate> {
    let titles = &context.titles;
    let mut found = Vec::new();
    let make =
        |kind, target: &str, argument: Option<String>, title: String, detail: Option<String>, name: &str| Candidate {
            action: CoreNamedAction {
                kind,
                target: target.to_owned(),
                argument,
                label: title.clone(),
                title,
                chip_icon: None,
                name: name.to_owned(),
                detail,
                names_target: false,
            },
            verb_words: Vec::new(),
        };
    let valid = |id: &str, name: &str| !id.trim().is_empty() && !name.trim().is_empty();
    let spaces: FastMap<_, _> = context
        .spaces
        .iter()
        .filter(|space| valid(&space.id, &space.name))
        .map(|space| (space.id.as_str(), space.name.as_str()))
        .collect();
    let tab = context.tab.as_ref().filter(|tab| spaces.contains_key(tab.space_id.as_str()));
    let today = words(&label(&titles.move_to_today));
    let pinned_words: Vec<String> =
        words(&label(&titles.move_to_pinned)).into_iter().filter(|word| !today.contains(word)).collect();
    for space in context.spaces.iter().filter(|space| valid(&space.id, &space.name)) {
        let tab_here = tab.is_some_and(|tab| tab.space_id == space.id);
        let pinned = tab.is_some_and(|tab| tab.pinned || tab.folder_id.is_some());
        // Focus on any Space (the one shown comes into view again); the tab to the Space's Today or pinned tabs,
        // unless it is there already.
        let rows = [
            (CoreNamedActionKind::GoToSpace, &titles.go_to_space, true, Vec::new()),
            (
                CoreNamedActionKind::MoveToToday,
                &titles.move_to_today,
                tab.is_some() && !(tab_here && !pinned),
                Vec::new(),
            ),
            (
                CoreNamedActionKind::MoveToPinned,
                &titles.move_to_pinned,
                tab.is_some() && !(tab_here && pinned),
                pinned_words.clone(),
            ),
        ];
        for (kind, template, offered, verb_words) in rows {
            if !offered {
                continue;
            }
            let mut candidate = make(kind, &space.id, None, titled(template, &space.name), None, &space.name);
            candidate.action.label = label(template);
            candidate.action.chip_icon = Some(space.icon.clone());
            candidate.verb_words = verb_words;
            found.push(candidate);
        }
    }
    for folder in context.folders.iter().filter(|folder| valid(&folder.id, &folder.name)) {
        let Some(&space) = spaces.get(folder.space_id.as_str()) else { continue };
        let detail = (spaces.len() > 1 && context.selected_space_id.as_deref() != Some(folder.space_id.as_str()))
            .then(|| space.to_owned());
        if let Some(tab) = tab
            && tab.folder_id.as_deref() != Some(folder.id.as_str())
        {
            found.push(make(
                CoreNamedActionKind::PinToFolder,
                &folder.id,
                None,
                titled(&titles.pin_to_folder, &folder.name),
                detail.clone(),
                &folder.name,
            ));
        }
        found.push(make(
            CoreNamedActionKind::OpenFolder,
            &folder.id,
            None,
            titled(&titles.open_folder, &folder.name),
            detail,
            &folder.name,
        ));
    }
    for extension in context.extensions.iter().filter(|ext| valid(&ext.id, &ext.name)) {
        found.push(make(
            CoreNamedActionKind::RunExtension,
            &extension.id,
            None,
            titled(&titles.run_extension, &extension.name),
            None,
            &extension.name,
        ));
        for command in &extension.commands {
            if !valid(&command.name, &command.title) || command.name.starts_with("_execute_") {
                continue;
            }
            // Found by the extension's name too, which the detail shows.
            found.push(make(
                CoreNamedActionKind::ExtensionCommand,
                &extension.id,
                Some(command.name.clone()),
                command.title.clone(),
                Some(extension.name.clone()),
                &format!("{} {}", command.title, extension.name),
            ));
        }
    }
    if let Some(name) = context.undo_name.as_deref().filter(|name| !name.trim().is_empty()) {
        found.push(make(CoreNamedActionKind::Undo, "", None, titled(&titles.undo, name), None, name));
    }
    if let Some(name) = context.redo_name.as_deref().filter(|name| !name.trim().is_empty()) {
        found.push(make(CoreNamedActionKind::Redo, "", None, titled(&titles.redo, name), None, name));
    }
    for pane in context.panes.iter().filter(|pane| valid(&pane.id, &pane.name)) {
        found.push(make(
            CoreNamedActionKind::OpenSettingsPane,
            &pane.id,
            None,
            titled(&titles.open_settings_pane, &pane.name),
            None,
            &pane.name,
        ));
    }
    found
}

/// Typed text shorter than this finds no action by its verb alone ("go", "pin"), so a short word lists pages.
const VERB_ONLY_MINIMUM: usize = 4;

/// The category on its own lists other Spaces. Adding a name searches for a specific target as usual.
pub(crate) fn lists_spaces(query: &str) -> bool {
    query.trim().eq_ignore_ascii_case("space")
}

/// When browsing Spaces, reserve rows for search and Ask, and let the destinations use the rest.
#[uniffi::export(name = "core_command_bar_action_limit")]
pub fn action_limit(query: String) -> u32 {
    if lists_spaces(&query) { (crate::command_bar::MAXIMUM_SUGGESTIONS - 2) as u32 } else { 6 }
}

/// The actions whose title (or name) has a word starting with each typed word, at most `maximum`: those whose thing the text
/// names first, the more of its words named the earlier, then the rest in the window's order.
pub fn named_actions(query: &str, context: &CoreNamedActionContext, maximum: usize) -> Vec<CoreNamedAction> {
    let terms = words(query);
    let typed: usize = terms.iter().map(|term| term.chars().count()).sum();
    if terms.is_empty() || typed < 2 || maximum == 0 {
        return Vec::new();
    }
    if lists_spaces(query) {
        // Leave two desktop action slots for Manage Spaces and New Space.
        let mut seen = FastSet::default();
        return candidates(context)
            .into_iter()
            .map(|candidate| candidate.action)
            .filter(|action| action.kind == CoreNamedActionKind::GoToSpace)
            .filter(|action| Some(&action.target) != context.selected_space_id.as_ref())
            .filter(|action| seen.insert(action.target.clone()))
            .take(maximum.min(crate::command_bar::MAXIMUM_SUGGESTIONS - 4))
            .map(|action| CoreNamedAction { names_target: true, ..action })
            .collect();
    }
    let mut ranked: Vec<(usize, usize, CoreNamedAction)> = candidates(context)
        .into_iter()
        .enumerate()
        .filter_map(|(order, candidate)| {
            let name_words = words(&candidate.action.name);
            let mut title_words = words(&candidate.action.title);
            title_words.extend(name_words.iter().cloned());
            if !terms.iter().all(|term| title_words.iter().any(|word| has_prefix(word, term))) {
                return None;
            }
            let named = terms.iter().filter(|term| name_words.iter().any(|word| has_prefix(word, term))).count();
            if named == 0 && typed < VERB_ONLY_MINIMUM {
                return None;
            }
            if !candidate.verb_words.is_empty()
                && !terms.iter().any(|term| candidate.verb_words.iter().any(|word| has_prefix(word, term)))
            {
                return None;
            }
            let mut action = candidate.action;
            action.names_target = named > 0;
            Some((named, order, action))
        })
        .collect();
    ranked.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    // Repeated records must not crowd other targets out of a limited list.
    let mut seen = FastSet::default();
    ranked
        .into_iter()
        .map(|(_, _, action)| action)
        .filter(|action| seen.insert((action.kind, action.target.clone(), action.argument.clone())))
        .take(maximum)
        .collect()
}

#[uniffi::export(name = "core_command_bar_named_actions")]
pub fn command_bar_named_actions(query: String, context: CoreNamedActionContext, maximum: u32) -> Vec<CoreNamedAction> {
    named_actions(&query, &context, maximum as usize)
}

/// Selection survives a refresh by target, not by the temporary slot in the current list.
#[uniffi::export(name = "core_command_bar_named_action_identity")]
pub fn named_action_identity(action: CoreNamedAction) -> String {
    format!("{ROW_PREFIX}{:?}/{}/{}", action.kind, action.target, action.argument.as_deref().unwrap_or_default())
}

/// The row address of the platform's `index`-th named action.
#[uniffi::export(name = "core_command_bar_named_action_row")]
pub fn named_action_row(index: u32) -> String {
    format!("{ROW_PREFIX}{index}")
}

/// The place in the platform's list a row address names, if it is a named action's.
#[uniffi::export(name = "core_command_bar_named_action_index")]
pub fn named_action_index(url: String) -> Option<u32> {
    let index: u32 = url.strip_prefix(ROW_PREFIX)?.parse().ok()?;
    (url == named_action_row(index)).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles() -> CoreNamedActionTitles {
        CoreNamedActionTitles {
            go_to_space: "Focus on {}".into(),
            move_to_today: "Move to Today in {}".into(),
            move_to_pinned: "Move to Pinned in {}".into(),
            pin_to_folder: "Pin to {}".into(),
            open_folder: "Open Folder {}".into(),
            run_extension: "Run {}".into(),
            undo: "Undo {}".into(),
            redo: "Redo {}".into(),
            open_settings_pane: "Open Settings \u{25B8} {}".into(),
        }
    }

    fn context() -> CoreNamedActionContext {
        CoreNamedActionContext {
            spaces: vec![
                CoreNamedSpace { id: "s1".into(), name: "Personal".into(), icon: "house".into() },
                CoreNamedSpace { id: "s2".into(), name: "Work".into(), icon: "briefcase".into() },
            ],
            selected_space_id: Some("s1".into()),
            tab: Some(CoreNamedTab { space_id: "s1".into(), pinned: false, folder_id: None }),
            folders: vec![
                CoreNamedFolder { id: "f1".into(), name: "Reading".into(), space_id: "s1".into() },
                CoreNamedFolder { id: "f2".into(), name: "Work Docs".into(), space_id: "s2".into() },
            ],
            extensions: vec![CoreNamedExtension {
                id: "e1".into(),
                name: "Dark Reader".into(),
                commands: vec![
                    CoreNamedExtensionCommand { name: "toggle".into(), title: "Toggle current site".into() },
                    CoreNamedExtensionCommand { name: "_execute_action".into(), title: String::new() },
                ],
            }],
            undo_name: Some("Close Tab".into()),
            redo_name: None,
            panes: vec![
                CoreNamedPane { id: "general".into(), name: "General".into() },
                CoreNamedPane { id: "advanced".into(), name: "Advanced".into() },
            ],
            titles: titles(),
        }
    }

    #[test]
    fn space_lists_other_spaces_in_sidebar_order_even_if_their_names_do_not_match() {
        let mut ctx = context();
        ctx.spaces[0].name = "Space 1".into();
        ctx.spaces.push(CoreNamedSpace { id: "s3".into(), name: "Home".into(), icon: "house".into() });
        let actions = named_actions("Space", &ctx, 6);
        assert_eq!(actions.iter().map(|a| a.target.as_str()).collect::<Vec<_>>(), ["s2", "s3"]);
        assert!(actions.iter().all(|a| a.kind == CoreNamedActionKind::GoToSpace));
        ctx.tab = None;
        assert_eq!(named_actions("space", &ctx, 6), actions);
        assert_eq!(named_actions("space", &ctx, 1), actions[..1]);
        assert_eq!(named_actions("space 1", &ctx, 6)[0].target, "s1");
        for i in 4..=8 {
            ctx.spaces.push(CoreNamedSpace { id: format!("s{i}"), name: format!("Desk {i}"), icon: "house".into() });
        }
        assert_eq!(named_actions("space", &ctx, action_limit("space".into()) as usize).len(), 7);
        assert_eq!(action_limit("space 1".into()), 6);
        ctx.spaces.clear();
        assert!(named_actions("space", &ctx, 6).is_empty());
    }

    fn found(query: &str) -> Vec<String> {
        named_actions(query, &context(), 6).into_iter().map(|action| action.title).collect()
    }

    #[test]
    fn a_space_name_finds_focusing_on_it_and_moving_there() {
        assert_eq!(
            found("work"),
            ["Focus on Work", "Move to Today in Work", "Pin to Work Docs", "Open Folder Work Docs"]
        );
        // The tab is in the Today of the Space shown: nothing moves it there.
        assert_eq!(found("personal"), ["Focus on Personal"]);
        assert_eq!(found("pin personal"), ["Move to Pinned in Personal"]);
        assert_eq!(found("focus on w"), ["Focus on Work"]);
        let work = named_actions("work", &context(), 6);
        assert_eq!(work[0].label, "Focus on");
        assert_eq!(work[0].name, "Work");
        assert_eq!(work[0].chip_icon.as_deref(), Some("briefcase"));
        assert_eq!(work[2].chip_icon, None);
    }

    #[test]
    fn the_verb_alone_needs_four_letters() {
        assert!(found("fo").is_empty());
        assert_eq!(found("undo"), ["Undo Close Tab"]);
        assert_eq!(found("focus"), ["Focus on Personal", "Focus on Work"]);
        assert!(found("w").is_empty());
    }

    #[test]
    fn names_rank_before_verbs() {
        let actions = named_actions("move work", &context(), 6);
        assert_eq!(actions[0].title, "Move to Today in Work");
        assert!(actions[0].names_target);
        let actions = named_actions("undo", &context(), 6);
        assert!(!actions[0].names_target);
    }

    #[test]
    fn folders_extensions_undo_and_panes() {
        assert_eq!(found("read"), ["Pin to Reading", "Open Folder Reading", "Run Dark Reader", "Toggle current site"]);
        assert_eq!(found("dark"), ["Run Dark Reader", "Toggle current site"]);
        assert_eq!(found("toggle site"), ["Toggle current site"]);
        assert_eq!(found("undo close"), ["Undo Close Tab"]);
        assert_eq!(found("settings adv"), ["Open Settings \u{25B8} Advanced"]);
        let docs = named_actions("docs", &context(), 6);
        assert_eq!(docs[0].detail.as_deref(), Some("Work"));
    }

    #[test]
    fn a_pinned_tab_moves_to_today_and_keeps_its_folder_out() {
        let mut context = context();
        context.tab = Some(CoreNamedTab { space_id: "s1".into(), pinned: true, folder_id: Some("f1".into()) });
        let titles: Vec<String> =
            named_actions("reading", &context, 6).into_iter().map(|action| action.title).collect();
        assert_eq!(titles, ["Open Folder Reading"]);
        let titles: Vec<String> =
            named_actions("personal", &context, 6).into_iter().map(|action| action.title).collect();
        assert_eq!(titles, ["Focus on Personal", "Move to Today in Personal"]);
    }

    #[test]
    fn without_a_tab_nothing_moves() {
        let mut context = context();
        context.tab = None;
        let titles: Vec<String> = named_actions("work", &context, 6).into_iter().map(|action| action.title).collect();
        assert_eq!(titles, ["Focus on Work", "Open Folder Work Docs"]);
    }

    #[test]
    fn invalid_targets_never_take_a_row() {
        let mut context = context();
        context.spaces[1].id.clear();
        context.folders[0].id = " ".into();
        context.extensions[0].commands[0].name.clear();
        context.extensions[0].commands[1].title = "Toolbar".into();
        context.undo_name = Some("  ".into());
        context.panes[0].name.clear();
        for query in ["work", "reading", "toggle", "undo", "general"] {
            assert!(named_actions(query, &context, 6).is_empty(), "{query}");
        }
        assert_eq!(named_actions("settings", &context, 6).len(), 1);
        assert_eq!(named_actions("focus", &context, 6).len(), 1);
        assert_eq!(named_actions("dark", &context, 6).len(), 1);
    }

    #[test]
    fn space_matches_keep_their_targets_through_assembly() {
        use crate::command_bar::{
            CoreCommandBarInput, CoreCommandSuggestion as Suggestion, CoreCommandSuggestionKind as Kind,
            CoreCommandSuggestionSource as Source, assemble,
        };
        let mut context = context();
        context.spaces.push(context.spaces[1].clone());
        context.spaces.push(CoreNamedSpace { id: "s3".into(), name: "Work".into(), icon: "star".into() });
        let actions = named_actions("work", &context, 4);
        assert_eq!(actions.iter().map(|action| action.target.as_str()).collect::<Vec<_>>(), ["s2", "s2", "s3", "s3"]);
        let search = Suggestion {
            kind: Kind::Search,
            display_text: "work".into(),
            resolved_url: "https://example.org/?q=work".into(),
            command_id: None,
            tab_ids: vec![],
            is_action: false,
            completion_text: None,
        };
        let local = actions
            .iter()
            .enumerate()
            .map(|(index, action)| Suggestion {
                kind: Kind::Command,
                display_text: action.title.clone(),
                resolved_url: named_action_row(index as u32),
                is_action: true,
                ..search.clone()
            })
            .collect();
        let input = CoreCommandBarInput {
            query: "work".into(),
            field: "work".into(),
            completion_removed: false,
            show_known_addresses: true,
            local,
            primary: Some(search),
            ai_search: None,
            remote: vec![],
        };
        let rows = assemble(&input);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].source, Source::Primary);
        for (index, row) in rows[1..].iter().enumerate() {
            assert_eq!(row.source, Source::Local { index: index as u32 });
        }
    }

    #[test]
    fn matching_an_email_or_accented_space_keeps_focus_and_today_together() {
        let mut context = context();
        context.spaces[1].name = "Réseau".into();
        context.spaces.push(CoreNamedSpace { id: "s3".into(), name: "user@reseau.test".into(), icon: "star".into() });
        let actions = named_actions("RESE", &context, 4);
        assert_eq!(
            actions.iter().map(|a| (a.kind, a.target.as_str())).collect::<Vec<_>>(),
            [
                (CoreNamedActionKind::GoToSpace, "s2"),
                (CoreNamedActionKind::MoveToToday, "s2"),
                (CoreNamedActionKind::GoToSpace, "s3"),
                (CoreNamedActionKind::MoveToToday, "s3")
            ]
        );
        assert_eq!(named_actions("pin rese", &context, 1)[0].kind, CoreNamedActionKind::MoveToPinned);
        assert!(named_actions("rese", &context, 0).is_empty());
    }

    #[test]
    fn a_reused_slot_does_not_identify_the_previous_target() {
        let mut context = context();
        let original = named_actions("work", &context, 1).remove(0);
        context.spaces[1].id = "replacement".into();
        let replacement = named_actions("work", &context, 1).remove(0);
        assert_eq!(original.title, replacement.title);
        assert_eq!(named_action_identity(original), "openarc-named-action:GoToSpace/s2/");
        assert_eq!(named_action_identity(replacement), "openarc-named-action:GoToSpace/replacement/");
    }

    #[test]
    fn rows_name_their_place() {
        assert_eq!(named_action_index(named_action_row(7)), Some(7));
        assert_eq!(named_action_index("openarc-command:newTab".into()), None);
        for invalid in ["", "+1", "01", "-1", "4294967296", "3/4", " 1"] {
            assert_eq!(named_action_index(format!("{ROW_PREFIX}{invalid}")), None);
        }
    }
}

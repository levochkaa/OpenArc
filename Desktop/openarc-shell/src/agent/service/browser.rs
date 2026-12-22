//! What agents reach of the browser beyond pages, as the AppKit interface's `BrowserAgentService` serves it: the
//! bookmarks, a Split View, the command bar and the app's commands.

use serde_json::{Value, json};

use super::{Answer, Params, front, required, text, web_url};
use crate::ui::{
    command_bar::Suggestion,
    settings::{
        shortcut_catalog::COMMANDS,
        strings::{t, tf},
    },
    shortcut_overrides,
};

/// The bookmarks, in folders' order, each with its folder's path; `query` keeps those whose title or address holds
/// it.
pub(super) fn bookmarks(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let items = cx.update(|cx| {
        let window = front(params, cx)?;
        window
            .read(cx)
            .map(|view| crate::bookmarks::bar_items(view.bookmark_profile()))
            .map_err(|_| "OpenArc has no window open.".to_owned())
    })?;
    let query = text(params, "query").map(str::to_lowercase);
    fn flatten(
        items: Vec<openarc_core::bookmarks::CoreBookmarkItem>,
        folder: &str,
        query: Option<&str>,
        found: &mut Vec<Value>,
    ) {
        for item in items {
            let title = crate::bookmarks::display_title(&item);
            if item.is_folder {
                let path = if folder.is_empty() { title } else { format!("{folder}/{title}") };
                flatten(item.children, &path, query, found);
                continue;
            }
            let url = item.url_string.unwrap_or_default();
            if query.is_none_or(|query| format!("{title} {url}").to_lowercase().contains(query)) {
                found.push(json!({"title": title, "url": url, "folder": folder}));
            }
        }
    }
    let mut found = Vec::new();
    flatten(items, "", query.as_deref(), &mut found);
    Ok(found.into())
}

/// Opens an address in a Split View with the tab shown.
pub(super) fn split(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let url = web_url(required(params, "url")?)?;
    cx.update(|cx| {
        let window = front(params, cx)?;
        let split = window.update(cx, |view, window, cx| view.agent_split(&url, window, cx)).unwrap_or(false);
        if !split {
            return Err("Split View is not available here.".to_owned());
        }
        Ok(json!({"split": url}))
    })
}

/// Shows the command bar with `query` typed in it and answers what it lists, or closes it.
pub(super) fn command_bar(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let close = params.get("close").and_then(Value::as_bool) == Some(true);
    let query = text(params, "query").unwrap_or_default().to_owned();
    // The bar lists what was typed once the window has handled the change, after this update.
    let bar = cx.update(|cx| {
        let window = front(params, cx)?;
        Ok::<_, String>(
            window
                .update(cx, |view, window, cx| view.agent_command_bar((!close).then_some(query.as_str()), window, cx))
                .ok()
                .flatten(),
        )
    })?;
    cx.update(|cx| {
        let Some(bar) = bar else { return Ok(json!({"open": false})) };
        let suggestions = bar.read(cx).suggestions().to_vec();
        let rows: Vec<(&str, String, String)> = suggestions
            .into_iter()
            .map(|suggestion| match suggestion {
                Suggestion::Open { url, title, kind, .. } => (kind.name(), title, url),
                Suggestion::SwitchToTab { url, title, .. } => ("openTab", title, url),
                Suggestion::Note { note, title, .. } => ("note", title, crate::notes::url(&note)),
                Suggestion::Command { plugin, command, title, .. } => {
                    ("command", title, format!("openarc-plugin://{plugin}/{command}"))
                }
                Suggestion::Ask { prompt } => {
                    ("aiSearch", "Ask in Chat".to_owned(), format!("openarc://chat/?ask={prompt}"))
                }
                Suggestion::Named { action, .. } => {
                    ("command", action.title.clone(), openarc_core::command_actions::named_action_identity(action))
                }
            })
            .collect();
        Ok(json!({
            "open": true,
            "results": rows.iter().map(|(_, title, _)| title.clone()).collect::<Vec<_>>(),
            "suggestions": rows
                .iter()
                .map(|(kind, title, url)| json!({"kind": kind, "title": title, "url": url}))
                .collect::<Vec<_>>(),
        }))
    })
}

/// A command's menu title, with the number it takes.
fn title(key: &str, number: &str) -> String {
    if number.is_empty() { t(key) } else { tf(key, &[number]) }
}

/// The app's commands with their titles and whether each can run now in the front window.
pub(super) fn commands(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    cx.update(|cx| {
        let window = front(params, cx)?;
        let available = window
            .update(cx, |view, window, cx| {
                let state = view.menu_state(window, cx);
                let allowed = view.command_check(&state);
                COMMANDS.iter().map(|(id, ..)| can_run(&allowed, id, window, cx)).collect::<Vec<_>>()
            })
            .map_err(|_| "OpenArc has no window open.".to_owned())?;
        Ok(COMMANDS
            .iter()
            .zip(available)
            .map(|((id, key, number, ..), available)| {
                json!({"id": id, "title": title(key, number), "available": available})
            })
            .collect::<Vec<_>>()
            .into())
    })
}

/// Whether the window does the command now: the window's state allows it, as in the Mac app, and something in the
/// window takes its action.
fn can_run(allowed: &impl Fn(&str) -> bool, id: &str, window: &gpui::Window, cx: &gpui::App) -> bool {
    allowed(id) && shortcut_overrides::action(id).is_some_and(|action| window.is_action_available(&*action, cx))
}

/// Runs a command, as its menu item does.
pub(super) fn command(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let name = required(params, "id")?.to_owned();
    if !COMMANDS.iter().any(|(id, ..)| *id == name) {
        return Err(format!("Unknown command {name}. See `openarc commands`."));
    }
    cx.update(|cx| {
        let window = front(params, cx)?;
        let ran = window
            .update(cx, |view, window, cx| {
                let state = view.menu_state(window, cx);
                let allowed = view.command_check(&state);
                let action = shortcut_overrides::action(&name).filter(|_| can_run(&allowed, &name, window, cx));
                action.map(|action| window.dispatch_action(action, cx)).is_some()
            })
            .unwrap_or(false);
        if !ran {
            return Err(format!("{name} is not available right now."));
        }
        Ok(json!({"ran": name}))
    })
}

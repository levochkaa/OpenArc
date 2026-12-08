//! Agents driving the shell: the `openarc` command line and its MCP server talk to the browser over a local socket,
//! the same socket and protocol the AppKit interface serves (docs/agent-access.md). It is open while Settings ▸
//! Advanced ▸ Let agents control OpenArc is on; the first time a program connects, the person is asked; while an
//! agent acts in a page, its window shows who it is, with Stop. Only macOS serves it yet.

// Only macOS serves agents yet; elsewhere what serves them is unused.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::{collections::HashMap, sync::Arc, time::Duration};

use gpui::{App, EntityId, Global};

use crate::ui::{
    motion::{Animated, Curve},
    settings::{
        prefs::{self, key},
        strings::tf,
    },
};

#[cfg(target_os = "macos")]
mod server;
#[cfg(target_os = "macos")]
mod service;

/// How long the pill stays after an agent's last action.
const PRESENCE_LINGERING: Duration = Duration::from_secs(4);

/// The program on the other end of the socket, named for the person (`BrowserAgentCaller`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Caller {
    pub agent: Option<String>,
    pub app_path: Option<String>,
    /// What an approval is remembered by.
    pub key: String,
    /// "Claude Code in Terminal".
    pub title: String,
}

/// The pill of one window.
struct Presence {
    caller: Caller,
    icon: Option<Arc<gpui::Image>>,
    opacity: Animated,
    stop_hovered: bool,
    /// Bumped by each action, so only the last one's timer hides the pill.
    generation: u64,
}

/// What a window draws of its pill.
pub(crate) struct PresenceView {
    pub label: String,
    pub stop: String,
    pub icon: Option<Arc<gpui::Image>>,
    pub opacity: Animated,
    pub stop_hovered: bool,
}

#[derive(Default)]
pub(crate) struct Agents {
    presence: HashMap<EntityId, Presence>,
    #[cfg(target_os = "macos")]
    service: service::Service,
}

impl Global for Agents {}

fn agents_mut(cx: &mut App) -> Option<&mut Agents> {
    cx.has_global::<Agents>().then(|| cx.global_mut::<Agents>())
}

/// Serves the agent socket while the setting is on, from now until the app quits.
pub fn install(cx: &mut App) {
    cx.set_global(Agents::default());
    #[cfg(target_os = "macos")]
    service::start(cx);
}

/// Opens the chats' browser socket at `path` (macOS), once, whatever the agent setting; false if it cannot.
#[cfg(target_os = "macos")]
pub(crate) fn start_chat_socket(path: &std::path::Path, cx: &mut App) -> bool {
    service::start_chat_socket(path, cx)
}

/// Whether the person lets agents in: the setting, on by default where OpenArc linked the `openarc` tool before.
pub(crate) fn access_enabled() -> bool {
    prefs::flag(key::AGENT_ACCESS, linked_agent_tool())
}

fn linked_agent_tool() -> bool {
    std::env::var_os("HOME")
        .and_then(|home| std::fs::read_link(std::path::PathBuf::from(home).join(".local/bin/openarc")).ok())
        .is_some_and(|target| target.to_string_lossy().ends_with("Contents/Resources/bin/openarc"))
}

/// The pill of the window whose view is `window`, while it shows or fades.
pub(crate) fn presence(window: EntityId, cx: &App) -> Option<PresenceView> {
    let presence = cx.try_global::<Agents>()?.presence.get(&window)?;
    // The fade's clock starts on the first frame that reads it: read the kept one, as the copy handed out keeps
    // its start only from there.
    presence.opacity.value();
    Some(PresenceView {
        label: tf("browser.agent.presence_title", &[&presence.caller.title]),
        stop: crate::ui::settings::strings::t("browser.agent.presence_stop"),
        icon: presence.icon.clone(),
        opacity: presence.opacity.clone(),
        stop_hovered: presence.stop_hovered,
    })
}

pub(crate) fn set_stop_hovered(window: EntityId, hovered: bool, cx: &mut App) {
    if let Some(presence) = agents_mut(cx).and_then(|agents| agents.presence.get_mut(&window)) {
        presence.stop_hovered = hovered;
    }
    redraw(window, cx);
}

/// Stop on the pill: agent access goes off, which closes the socket and every agent's connection until the person
/// turns it on again in Settings.
pub(crate) fn stop_from_pill(cx: &mut App) {
    prefs::set_flag(key::AGENT_ACCESS, false);
    let windows: Vec<EntityId> =
        cx.try_global::<Agents>().map(|agents| agents.presence.keys().copied().collect()).unwrap_or_default();
    for window in windows {
        hide_presence(window, cx);
    }
    #[cfg(target_os = "macos")]
    service::refresh_access(cx);
}

/// Shows `caller` acting in the window whose view is `window`, or keeps its pill up while it goes on acting.
pub(crate) fn show_presence(window: EntityId, caller: &Caller, cx: &mut App) {
    let Some(agents) = agents_mut(cx) else { return };
    let presence = agents.presence.entry(window).or_insert_with(|| Presence {
        caller: caller.clone(),
        icon: None,
        opacity: Animated::new(0.),
        stop_hovered: false,
        generation: 0,
    });
    if presence.caller != *caller || presence.icon.is_none() {
        presence.caller = caller.clone();
        presence.icon = caller_icon(caller);
    }
    if presence.opacity.target() < 1. {
        presence.opacity.set(1., Curve::EaseInOut(if crate::ui::motion::reduce_motion() { 0. } else { 0.2 }));
    }
    presence.generation += 1;
    let generation = presence.generation;
    redraw(window, cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(PRESENCE_LINGERING).await;
        cx.update(|cx| {
            let current = cx.try_global::<Agents>().and_then(|agents| agents.presence.get(&window));
            if current.is_some_and(|presence| presence.generation == generation) {
                hide_presence(window, cx);
            }
        });
    })
    .detach();
}

fn hide_presence(window: EntityId, cx: &mut App) {
    let Some(presence) = agents_mut(cx).and_then(|agents| agents.presence.get_mut(&window)) else {
        return;
    };
    presence.opacity.set(0., Curve::EaseInOut(if crate::ui::motion::reduce_motion() { 0. } else { 0.3 }));
    redraw(window, cx);
}

fn caller_icon(caller: &Caller) -> Option<Arc<gpui::Image>> {
    #[cfg(target_os = "macos")]
    {
        let path = caller.app_path.as_deref()?;
        let png = openarc_native::agent::app_icon_png(path, 16., 2.)?;
        Some(Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = caller;
        None
    }
}

/// Draws the browser window whose view is `window` again.
fn redraw(window: EntityId, cx: &mut App) {
    for handle in crate::ui::window::windows::agent_windows(cx) {
        if handle.entity(cx).is_ok_and(|view| view.entity_id() == window) {
            handle.update(cx, |_, _, cx| cx.notify()).ok();
        }
    }
}

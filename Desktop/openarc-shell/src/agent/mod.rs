//! Agents driving the shell: the `openarc` command line and its MCP server talk to the browser over a local socket,
//! the same socket and protocol the AppKit interface serves (docs/agent-access.md). It is open while Settings ▸
//! Advanced ▸ Let agents control OpenArc is on; the first time a program connects, the person is asked; while an
//! agent acts in a page, its window shows who it is, with Stop. Every platform serves it (on Windows through AF_UNIX);
//! the chat's own socket beside it (docs/chat.md) asks nobody.

use std::{collections::HashMap, sync::Arc, time::Duration};

use gpui::{App, EntityId, Global};

use crate::ui::{
    motion::{Animated, Curve},
    settings::{
        prefs::{self, key},
        strings::tf,
    },
};

pub mod client;
mod server;
pub(crate) mod service;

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
    service: service::Service,
}

impl Global for Agents {}

fn agents_mut(cx: &mut App) -> Option<&mut Agents> {
    cx.has_global::<Agents>().then(|| cx.global_mut::<Agents>())
}

/// Serves the agent socket while the setting is on, from now until the app quits.
pub fn install(cx: &mut App) {
    cx.set_global(Agents::default());
    service::start(cx);
}

/// Opens the chats' browser socket at `path`, once, whatever the agent setting; false if it cannot.
pub(crate) fn start_chat_socket(path: &std::path::Path, cx: &mut App) -> bool {
    service::start_chat_socket(path, cx)
}

/// The socket a browser started with `arguments` (the program first) serves agents on.
#[cfg(target_os = "linux")]
pub(crate) fn socket_path_for(arguments: Vec<String>) -> std::path::PathBuf {
    service::socket_path_of(arguments)
}

/// Whether the person lets agents in: the setting, on until they turn it off. Each new agent is still asked about.
pub(crate) fn access_enabled() -> bool {
    prefs::flag(key::AGENT_ACCESS, true)
}

/// The person set agent access themselves, rather than leaving its default.
fn access_chosen() -> bool {
    prefs::defaults_has(key::AGENT_ACCESS)
}

/// The pill of the window whose view is `window`, while it shows or fades.
/// The session whose own tab `tab` is: what that tab's page opens (a popup, a form sent to a new tab) is the
/// agent's too, behind the page the person looks at.
pub(crate) fn owner_of_tab(tab: &str, cx: &App) -> Option<String> {
    cx.try_global::<Agents>()?.service.owner_of_tab(tab)
}

/// The tabs agents' sessions own (the chat's and the command line's alike), which the sidebar lists under Agents.
pub(crate) fn owned_tabs(cx: &App) -> std::collections::HashSet<String> {
    cx.try_global::<Agents>().map(|agents| agents.service.owned_tabs()).unwrap_or_default()
}

/// Gives `session` the tab one of its own tabs opened.
pub(crate) fn adopt_child(tab: &str, session: &str, cx: &mut App) {
    if cx.has_global::<Agents>() {
        cx.global_mut::<Agents>().service.adopt_child(tab, session);
        cx.refresh_windows();
    }
}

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
    service::refresh_access(cx);
}

/// The person forgot this agent in Settings: its day of sign-ins with saved passwords ends too.
pub(crate) fn forget_signins(key: &str, cx: &mut App) {
    if let Some(agents) = agents_mut(cx) {
        agents.service.forget_signins(key);
    }
}

pub(crate) use service::{Known, press_known, ui_clicks, ui_holds_control};

/// Whether an `openarc ui` action is under way: a menu or question that opens now is its doing.
pub(crate) fn ui_acting() -> bool {
    crate::WINDOWLESS || service::ui_acting()
}

/// Whether a window shows what the pointer is over: the active one, and one `openarc ui hover` points in, which may be
/// behind another app's.
pub(crate) fn shows_hover(window: &gpui::Window) -> bool {
    window.is_window_active() || points_in(window)
}

/// Whether the pointer of `openarc ui hover` rests in a window.
pub(crate) fn points_in(window: &gpui::Window) -> bool {
    service::ui_points_in(window.window_handle().window_id())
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
        Some(Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png)))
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

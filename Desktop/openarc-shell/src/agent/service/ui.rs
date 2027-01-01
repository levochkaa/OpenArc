//! `openarc ui`: OpenArc's own interface for agents and checks. Reading draws a frame with the accessibility tree on
//! request (`Window::draw_a11y_tree`), so nothing is built while nobody asks and a covered window reads as well as
//! one on screen. Acting sends the window the events a mouse and a keyboard send it, to what a click there would
//! really reach, and answers with what changed. What approves, signs in or changes what agents may do takes only the
//! person's own input: the components say so (`person_only`) and `openarc_core::agent::ui` keeps a second list.

mod place;

use std::{cell::Cell, collections::HashMap, time::Duration};

use gpui::{
    A11yNodePlace, AnyWindowHandle, App, AsyncApp, Bounds, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Size, TouchPhase, Window,
    WindowId,
    accesskit::{Action, Node, NodeId, Role, Toggled},
    point, px,
};
use openarc_core::agent::{
    report,
    ui::{self as core, UiControl, UiTarget, UiWindow},
};
use serde_json::{Map, Value, json};

use super::{Agents, Answer, Caller, Params, flag, output_path, required, sleep, text};
use crate::clock::Instant;
use crate::ui::{
    command_bar::CommandBar,
    dialogs,
    downloads::DownloadsTray,
    find_bar::FindBar,
    password_prompt::PasswordPrompt,
    permission_prompt::PermissionPrompt,
    popup_menu::{self, MenuPanel},
    window::{BrowserWindow, windows},
};

/// How often a wait reads the interface again, and how long an action waits for the interface to stop changing.
const POLL_MS: u64 = 25;
const SETTLE_LIMIT: Duration = Duration::from_millis(1500);
/// How long an action that changed nothing so far is given to.
const CHANGE_LIMIT: Duration = Duration::from_millis(400);
/// The longest an action takes, after which what opens is no longer its doing.
const ACTION_LIMIT: Duration = Duration::from_secs(30);
/// Equal reads in a row that count as settled.
const STILL_READS: usize = 3;
/// How long `wait` and `expect` look for their control unless told.
const WAIT_LIMIT_MS: f64 = 10_000.;
const EXPECT_LIMIT_MS: f64 = 1_000.;
/// How long an action waits for the person to stop typing or dragging in OpenArc.
const PERSON_LIMIT: Duration = Duration::from_secs(5);
/// Between the two clicks of a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(100);
/// In the refusal of a click that would reach another control.
const COVERED: &str = " is covered by ";
/// Wheel events sent to bring a control into view.
const SCROLL_TRIES: usize = 24;
/// Lifts `person_only` in a check's own copy, never in an app a person uses: see [`tests_protected`].
const PROTECTED_FLAG: &str = "--ui-press-protected";

thread_local! {
    /// Until when what opens is an agent's doing, see [`acting`].
    static ACTING: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The window `ui hover` left the pointer in, until the next action.
    static POINTS_IN: Cell<Option<gpui::WindowId>> = const { Cell::new(None) };
    /// The window of the last `ui hover`, where its pointer still rests.
    static HOVERED: Cell<Option<AnyWindowHandle>> = const { Cell::new(None) };
    /// What `ui drag --hold` keeps pressed.
    static HELD: Cell<Option<Held>> = const { Cell::new(None) };
    /// See [`clicks`].
    static CLICKS: Cell<bool> = const { Cell::new(false) };
    /// Since when `ui press --hold` keeps Control down.
    static CONTROL_HELD: Cell<Option<Instant>> = const { Cell::new(None) };
    /// What size a window had before the first `ui resize`.
    static SIZE_BEFORE: Cell<Option<(WindowId, Size<Pixels>)>> = const { Cell::new(None) };
}

/// The button an agent holds down, and where.
#[derive(Clone, Copy, PartialEq)]
struct Held {
    handle: AnyWindowHandle,
    point: Point<Pixels>,
    modifiers: Modifiers,
    since: Instant,
}

/// After which a button nobody let go comes up by itself.
const HOLD_LIMIT: Duration = Duration::from_secs(10);

/// Whether an `openarc ui` action is under way. On the Mac a menu or question it opens is then the shell's own, as on
/// Windows and Linux, not the system's: the person sees it, and the agent reads and presses it like the rest.
pub(crate) fn acting() -> bool {
    ACTING.get().is_some_and(|until| Instant::now() < until)
}

/// Whether `ui hover` left its pointer in the window, which then shows it although it is not the active one.
pub(crate) fn points_in(window: gpui::WindowId) -> bool {
    POINTS_IN.get() == Some(window)
}

/// Whether the event being handled is an agent's click, sent inside the app: on Windows the system presses a caption
/// button itself, and it never sees this one.
pub(crate) fn clicks() -> bool {
    CLICKS.get()
}

/// Whether `ui press Control+… --hold` keeps Control down, which the system's keyboard knows nothing of.
pub(crate) fn holds_control() -> bool {
    CONTROL_HELD.get().is_some_and(|since| since.elapsed() < HOLD_LIMIT)
}

/// Does what an agent asked for at once; what it asks the person shows in the shell's own card, see [`acting`].
pub(super) fn as_agent<T>(act: impl FnOnce() -> T) -> T {
    let before = ACTING.replace(Some(Instant::now() + ACTION_LIMIT));
    let answer = act();
    ACTING.set(before);
    answer
}

/// Refs of the interface's controls, the same while the app runs.
#[derive(Default)]
pub(in crate::agent) struct Refs {
    next: u32,
    nodes: HashMap<(WindowId, NodeId), u32>,
    windows: Vec<WindowId>,
    popups: Vec<WindowId>,
    recent: Recent,
    /// What each ref was when an agent last read it: its role and name.
    shown: HashMap<String, (String, String)>,
    /// Where `ui mark` found what it was asked for.
    marks: HashMap<String, Bounds<Pixels>>,
}

impl Refs {
    fn node(&mut self, window: WindowId, node: NodeId) -> String {
        let next = &mut self.next;
        let number = *self.nodes.entry((window, node)).or_insert_with(|| {
            *next += 1;
            *next
        });
        format!("u{number}")
    }

    /// `w2`, or `p2` for what is `over` another window. Those count apart: a menu or the command bar is a window of its
    /// own on one system and a part of the window on another, and the windows' numbers must not depend on it.
    fn window(&mut self, window: WindowId, over: bool) -> String {
        let (letter, known) = if over { ('p', &mut self.popups) } else { ('w', &mut self.windows) };
        let index = known.iter().position(|known| *known == window).unwrap_or_else(|| {
            known.push(window);
            known.len() - 1
        });
        format!("{letter}{}", index + 1)
    }
}

/// The windows by when each last opened, came forward or took an agent's click, the latest first: their order where
/// the system does not tell it.
#[derive(Default)]
struct Recent {
    order: Vec<WindowId>,
    /// The active window and the front browser window as last seen.
    leading: [Option<WindowId>; 2],
}

impl Recent {
    fn note(&mut self, open: &[WindowId], leading: [Option<WindowId>; 2]) {
        self.order.retain(|window| open.contains(window));
        for (now, before) in leading.into_iter().zip(self.leading) {
            if let Some(window) = now.filter(|_| now != before) {
                self.raise(window);
            }
        }
        self.leading = leading;
        for &window in open {
            if !self.order.contains(&window) {
                self.order.insert(0, window);
            }
        }
    }

    fn raise(&mut self, window: WindowId) {
        self.order.retain(|other| *other != window);
        self.order.insert(0, window);
    }

    fn place(&self, window: WindowId) -> usize {
        self.order.iter().position(|other| *other == window).unwrap_or(usize::MAX)
    }
}

/// Sorts windows front to back. `listed` is the window's place in the system's order, `recent` in [`Recent`]'s. A
/// window the system leaves out is hidden on the Mac. Elsewhere the system orders none, or leaves out the pop-ups,
/// which are over the rest: the keys go to one with something focused, and one without (a tray, a notice) is last.
fn rank(over: bool, listed: Option<usize>, focused: bool, recent: usize, orders_all: bool) -> (u8, usize) {
    match listed {
        _ if over => (0, listed.unwrap_or(recent)),
        Some(place) => (2, place),
        None if focused && !orders_all => (1, recent),
        None => (3, recent),
    }
}

// MARK: - Reading

/// A window as read: its outline and where each control is.
struct Read {
    handle: AnyWindowHandle,
    /// What is kept for the person is marked and refused: not in a check's copy, nor for its control file.
    protects: bool,
    window: UiWindow,
    /// Each control's node, its container's index and its place.
    nodes: Vec<(NodeId, Option<usize>, Option<A11yNodePlace>)>,
    bounds: Bounds<Pixels>,
}

/// A menu, a question or a popover, which is in front of every window while it is open.
fn is_over(handle: &AnyWindowHandle) -> bool {
    handle.downcast::<MenuPanel>().is_some()
        || dialogs::is_dialog(handle)
        || crate::ui::window::is_popover(handle)
        || crate::ui::settings::is_popover(handle)
}

/// Whether the window is a part of another one that has a window of its own only on some systems.
fn opens_over(handle: &AnyWindowHandle) -> bool {
    is_over(handle)
        || handle.downcast::<CommandBar>().is_some()
        || handle.downcast::<FindBar>().is_some()
        || handle.downcast::<DownloadsTray>().is_some()
        || crate::ui::tooltip::is_tooltip(*handle)
}

/// The windows an agent may read, front to back. A private window's or another profile's stay out, and with one in
/// front so do the panels over it, which may show its tabs. A check that acts as the person sees them all.
fn handles(cx: &mut App) -> (Vec<AnyWindowHandle>, usize) {
    let allowed: Vec<WindowId> =
        windows::agent_windows(cx).into_iter().map(|handle| gpui::AnyWindowHandle::from(handle).window_id()).collect();
    let mut all = cx.windows();
    all.retain(|handle| !crate::platform::is_leaving(handle.window_id()));
    let open: Vec<WindowId> = all.iter().map(AnyWindowHandle::window_id).collect();
    let leading = [cx.active_window().map(|handle| handle.window_id()), allowed.first().copied()];
    cx.global_mut::<Agents>().service.ui.recent.note(&open, leading);
    let stack: Vec<WindowId> = cx.window_stack().unwrap_or_default().iter().map(|handle| handle.window_id()).collect();
    all.sort_by_cached_key(|handle| {
        let id = handle.window_id();
        let over = is_over(handle);
        let listed = stack.iter().position(|other| *other == id);
        let focused = handle.update(cx, |_, window, cx| window.focused(cx).is_some()).unwrap_or(false);
        let recent = cx.global::<Agents>().service.ui.recent.place(id);
        rank(over, listed, focused, recent, cfg!(target_os = "macos"))
    });
    let is_private = |handle: &AnyWindowHandle| {
        handle.downcast::<BrowserWindow>().is_some() && !allowed.contains(&handle.window_id())
    };
    let all_allowed = tests_protected();
    let front_is_private = windows::front_is_private(cx) && !all_allowed;
    let count = all.len();
    let kept: Vec<AnyWindowHandle> = all
        .into_iter()
        .filter(|handle| all_allowed || !is_private(handle))
        .filter(|handle| !front_is_private || allowed.contains(&handle.window_id()))
        .collect();
    let left_out = count - kept.len();
    (kept, left_out)
}

/// Every window with its controls. A window that shows nothing to read (a tooltip, a picture) is left out, but not a
/// browser window: with its sidebar away it may show only the page, and it still takes keys.
fn read(cx: &mut App) -> Vec<Read> {
    let (handles, _) = handles(cx);
    let mut reads = Vec::new();
    for handle in handles {
        reads.extend(read_window(handle, !tests_protected(), cx));
    }
    if let Some(front) = reads.first_mut() {
        front.window.front = true;
    }
    reads
}

fn read_window(handle: AnyWindowHandle, protects: bool, cx: &mut App) -> Option<Read> {
    let mut refs = std::mem::take(&mut cx.global_mut::<Agents>().service.ui);
    let read = handle
        .update(cx, |_, window, cx| {
            if !window.draw_a11y_tree(cx) {
                return None;
            }
            let update = window.last_a11y_tree_update()?;
            let nodes: HashMap<NodeId, &Node> = update.nodes.iter().map(|(id, node)| (*id, node)).collect();
            let root = nodes.get(&update.tree.as_ref().map_or(update.focus, |tree| tree.root))?;
            // The app's text fields keep the keyboard in an element inside the one with the role.
            let focus = window.a11y_focus_node().unwrap_or(update.focus);
            let mut controls: Vec<UiControl> = Vec::new();
            let mut places = Vec::new();
            // Depth first in the order drawn: (node, depth, container).
            let mut pending: Vec<(NodeId, usize, Option<usize>)> =
                root.children().iter().rev().map(|child| (*child, 0, None)).collect();
            while let Some((id, depth, container)) = pending.pop() {
                let Some(node) = nodes.get(&id) else { continue };
                let place = window.a11y_node_place(id);
                let mut control = control(node, depth);
                control.person_only = protects
                    && (place.is_some_and(|place| place.person_only)
                        || core::is_person_only(&control.id)
                        || container.is_some_and(|container| controls[container].person_only));
                control.offscreen = place.is_some_and(|place| is_empty(place.visible));
                // A row that only holds a named button is not itself something to act on.
                let acts = UiControl::is_interactive_role(&control.role)
                    && !(control.role == "row" && control.name.is_empty());
                if acts || node.supports_action(Action::Click) {
                    control.reference = refs.node(handle.window_id(), id);
                }
                if focus == id {
                    control.states.push("focused");
                }
                let index = controls.len();
                controls.push(control);
                places.push((id, container, place));
                pending.extend(node.children().iter().rev().map(|child| (*child, depth + 1, Some(index))));
            }
            (!controls.is_empty() || handle.downcast::<BrowserWindow>().is_some()).then(|| Read {
                handle,
                protects,
                window: UiWindow {
                    reference: refs.window(handle.window_id(), opens_over(&handle)),
                    title: window_name(&controls, window),
                    front: false,
                    controls,
                },
                nodes: places,
                bounds: window.bounds(),
            })
        })
        .ok()
        .flatten();
    cx.global_mut::<Agents>().service.ui = refs;
    read
}

fn is_empty(bounds: Bounds<Pixels>) -> bool {
    bounds.size.width <= px(0.) || bounds.size.height <= px(0.)
}

fn window_name(controls: &[UiControl], window: &Window) -> String {
    let title = window.window_title();
    if !title.trim().is_empty() {
        return title;
    }
    let is_menu =
        !controls.is_empty() && controls.iter().all(|control| ["menu", "menuitem"].contains(&control.role.as_str()));
    if is_menu { "Menu" } else { "OpenArc" }.to_owned()
}

fn control(node: &Node, depth: usize) -> UiControl {
    let role = core::role_name(&format!("{:?}", node.role()));
    let text = node.value().filter(|value| !value.is_empty()).map(str::to_owned);
    let label = node.label().filter(|label| !label.is_empty()).map(str::to_owned);
    // A text's own words are its name.
    let (name, value) = match (label, text) {
        (None, Some(text)) if node.role() == Role::Label => (text, None),
        (Some(label), text) => (label, text),
        (None, text) => (node.placeholder().unwrap_or_default().to_owned(), text),
    };
    let value = value.or_else(|| node.numeric_value().map(|value| value.to_string()));
    let mut states = Vec::new();
    match node.toggled() {
        Some(Toggled::True) => states.push("checked"),
        Some(Toggled::Mixed) => states.push("mixed"),
        Some(Toggled::False) | None => {}
    }
    if node.is_selected() == Some(true) {
        states.push("selected");
    }
    match node.is_expanded() {
        Some(true) => states.push("expanded"),
        Some(false) => states.push("collapsed"),
        None => {}
    }
    if node.is_disabled() {
        states.push("disabled");
    }
    UiControl {
        depth,
        role,
        name,
        id: node.author_id().unwrap_or_default().to_owned(),
        value,
        states,
        ..UiControl::default()
    }
}

/// The windows `--window` leaves: all of them, or the one named by its ref or the start of its title.
fn chosen(reads: Vec<Read>, params: &Params) -> Result<Vec<Read>, String> {
    let Some(wanted) = text(params, "window") else { return Ok(reads) };
    let reference = wanted.trim_start_matches('@');
    let lower = wanted.to_lowercase();
    let titles: Vec<String> =
        reads.iter().map(|read| format!("{} \"{}\"", read.window.reference, read.window.title)).collect();
    let kept: Vec<Read> = reads
        .into_iter()
        .filter(|read| read.window.reference == reference || read.window.title.to_lowercase().starts_with(&lower))
        .collect();
    if kept.is_empty() {
        return Err(format!("No window {wanted}. Open now: {}.", titles.join(", ")));
    }
    Ok(kept)
}

fn views(reads: &[Read]) -> Vec<UiWindow> {
    reads.iter().map(|read| read.window.clone()).collect()
}

/// Where the controls that act show in their windows.
fn places(reads: &[Read]) -> Vec<Option<Bounds<Pixels>>> {
    reads
        .iter()
        .flat_map(|read| read.window.controls.iter().zip(&read.nodes))
        .filter(|(control, _)| !control.reference.is_empty())
        .map(|(_, (_, _, place))| place.map(|place| place.visible))
        .collect()
}

/// Remembers what each ref is as the agent reads it, so a ref that became another control is not pressed.
fn note_shown(windows: &[UiWindow], cx: &mut App) {
    let shown = &mut cx.global_mut::<Agents>().service.ui.shown;
    for control in windows.iter().flat_map(|window| &window.controls).filter(|control| !control.reference.is_empty()) {
        shown.insert(control.reference.clone(), (control.role.clone(), control.name.clone()));
    }
}

fn located(reads: &[Read], target: &str, cx: &App) -> Result<(usize, usize), String> {
    let views = views(reads);
    let (window, index) = core::locate(&views, &UiTarget::parse(target)?)?;
    let control = &views[window].controls[index];
    if target.starts_with('@')
        && let Some((role, name)) = cx.global::<Agents>().service.ui.shown.get(&control.reference)
        && core::is_another((role, name), control)
    {
        return Err(format!(
            "@{} was {role} \"{name}\" and is {} now. Read the interface again.",
            control.reference,
            control.title()
        ));
    }
    Ok((window, index))
}

// MARK: - Commands

pub(super) async fn ui(cx: &AsyncApp, method: &str, params: &Params, caller: Option<&Caller>) -> Answer {
    match method {
        "ui.windows" => Ok(cx.update(window_list)),
        "ui.snapshot" => cx.update(|cx| snapshot(params, cx)),
        "ui.find" => cx.update(|cx| {
            let reads = chosen(read(cx), params)?;
            let windows = views(&reads);
            note_shown(&windows, cx);
            let found = core::found(&windows, required(params, "query")?);
            if found.is_empty() {
                return Err(format!("Nothing in the interface matches \"{}\".", required(params, "query")?));
            }
            Ok(json!({"snapshot": report::budget(found, report::snapshot_budget())}))
        }),
        "ui.wait" => wait(cx, params, WAIT_LIMIT_MS).await,
        "ui.expect" => wait(cx, params, EXPECT_LIMIT_MS).await,
        "ui.mark" => cx.update(|cx| place::mark(params, cx)),
        "ui.screenshot" => cx.update(|cx| screenshot(params, cx)),
        "ui.coverage" => cx.update(|cx| coverage(params, cx)),
        "ui.click" | "ui.rclick" | "ui.dblclick" | "ui.hover" | "ui.drag" | "ui.fill" | "ui.press" | "ui.scroll"
        | "ui.move" | "ui.drop" | "ui.resize" => act(cx, method, params, caller).await,
        _ => Err(format!("Unknown command {}. Run `openarc ui help`.", method.replace('.', " "))),
    }
}

fn window_list(cx: &mut App) -> Value {
    let (_, private) = handles(cx);
    let windows: Vec<Value> = read(cx)
        .iter()
        .map(|read| {
            json!({
                "window": read.window.reference,
                "title": read.window.title,
                "front": read.window.front,
                "controls": read.window.controls.iter().filter(|control| !control.reference.is_empty()).count(),
                "x": f64::from(f32::from(read.bounds.origin.x)),
                "y": f64::from(f32::from(read.bounds.origin.y)),
                "width": f64::from(f32::from(read.bounds.size.width)),
                "height": f64::from(f32::from(read.bounds.size.height)),
            })
        })
        .collect();
    json!({"windows": windows, "leftOut": private})
}

fn snapshot(params: &Params, cx: &mut App) -> Answer {
    let mut reads = chosen(read(cx), params)?;
    if let Some(target) = text(params, "target") {
        let (window, index) = located(&reads, target, cx)?;
        let mut read = reads.swap_remove(window);
        let controls = &read.window.controls;
        let depth = controls[index].depth;
        let end = controls[index + 1..]
            .iter()
            .position(|control| control.depth <= depth)
            .map_or(controls.len(), |length| index + 1 + length);
        read.window.controls = controls[index..end].to_vec();
        for control in &mut read.window.controls {
            control.depth -= depth;
        }
        reads = vec![read];
    }
    let windows = views(&reads);
    note_shown(&windows, cx);
    let mut outline = core::outline(&windows, flag(params, "interactive"), flag(params, "ids"));
    if text(params, "target").is_none() {
        for line in system_windows(cx) {
            outline += &format!("\n{line}");
        }
    }
    let outline = if flag(params, "full") { outline } else { report::budget(outline, report::snapshot_budget()) };
    Ok(json!({"snapshot": outline}))
}

/// A line for each window OpenArc shows but does not draw: the system's panels and an extension's popup.
fn system_windows(cx: &mut App) -> Vec<String> {
    let mut titles = openarc_native::commands::system_windows();
    for handle in windows::agent_windows(cx) {
        if handle.read(cx).is_ok_and(BrowserWindow::shows_extension_popup) {
            titles.push("Extension".to_owned());
        }
    }
    titles.iter().map(|title| format!("- system window \"{title}\" [use openarc computer]")).collect()
}

/// Waits until the target shows (or is gone, has the value, or the interface stands still), reading every few
/// milliseconds rather than sleeping a guess.
async fn wait(cx: &AsyncApp, params: &Params, limit: f64) -> Answer {
    let limit = params.get("ms").and_then(Value::as_f64).unwrap_or(limit).clamp(0., 120_000.);
    let start = Instant::now();
    if flag(params, "settled") {
        let (windows, still) = settle(cx, Duration::from_millis(limit as u64), None, true).await;
        cx.update(|cx| note_shown(&windows, cx));
        if !still {
            return Err(format!("The interface still changes after {limit} ms."));
        }
        if text(params, "target").is_none() {
            return Ok(json!({"waited": start.elapsed().as_millis() as u64}));
        }
    }
    let target = required(params, "target")?.to_owned();
    let gone = flag(params, "gone");
    let value = params.get("value").and_then(Value::as_str);
    let states: Vec<&str> = text(params, "state").map(|states| states.split(',').collect()).unwrap_or_default();
    loop {
        let outcome = cx.update(|cx| {
            let reads = chosen(read(cx), params)?;
            if place::is_area(&target) {
                place::check(&reads, &target, params, cx)?;
                return Ok(json!({"found": target.clone(), "states": []}));
            }
            let mut windows = views(&reads);
            if gone {
                // The rows of the Spaces beside the one shown are read too, and show nowhere.
                windows.iter_mut().for_each(|window| window.controls.retain(|control| !control.offscreen));
            }
            let (window, index) = match core::locate(&windows, &UiTarget::parse(&target)?) {
                Ok(found) if gone => {
                    return Err(format!("{} still shows.", windows[found.0].controls[found.1].title()));
                }
                // Several of them still show; none is what was asked for.
                Err(error) if gone && error.contains("controls match") => return Err(error),
                Err(_) if gone => return Ok(json!({"gone": target.clone()})),
                found => found?,
            };
            let control = &windows[window].controls[index];
            if let Some(wanted) = value {
                let empty = ["textbox", "searchbox"].contains(&control.role.as_str());
                let now = control.value.as_deref().unwrap_or(if empty { "" } else { &control.name });
                if now != wanted {
                    return Err(format!("{} has \"{now}\", not \"{wanted}\".", control.title()));
                }
            }
            for state in &states {
                let (state, wanted) = state.strip_prefix("not-").map_or((*state, true), |state| (state, false));
                if control.states.contains(&state) != wanted {
                    let is = if wanted { "is not" } else { "is" };
                    return Err(format!("{} {is} {state}.", control.title()));
                }
            }
            place::check(&reads, &target, params, cx)?;
            note_shown(&windows, cx);
            Ok(json!({"found": control.title(), "value": control.value, "states": control.states}))
        });
        match outcome {
            Ok(answer) => return Ok(answer),
            Err(error) if start.elapsed().as_secs_f64() * 1000. >= limit => return Err(error),
            Err(_) => sleep(cx, POLL_MS).await,
        }
    }
}

/// Reads until the interface stops changing or `limit` passes: the last read, and whether it stood still. While it is
/// as `before` an action, the change may be on its way: a popover fades before it goes. With `moving`, what acts must
/// also stay in its place, as a Space's page that slides in does not.
async fn settle(cx: &AsyncApp, limit: Duration, before: Option<&[UiWindow]>, moving: bool) -> (Vec<UiWindow>, bool) {
    let start = Instant::now();
    let look = || {
        let reads = cx.update(read);
        (views(&reads), if moving { places(&reads) } else { Vec::new() })
    };
    let mut last = look();
    let mut still = 1;
    loop {
        sleep(cx, POLL_MS).await;
        let now = look();
        still = if now == last { still + 1 } else { 1 };
        last = now;
        let waits = before.is_some_and(|before| before == last.0) && start.elapsed() < CHANGE_LIMIT;
        if still >= STILL_READS && !waits {
            return (last.0, true);
        }
        if start.elapsed() >= limit {
            return (last.0, false);
        }
    }
}

// MARK: - Acting

/// `tests_protected` lets a check press what is kept for the person: only a copy started for checks, with a data
/// folder and a socket of its own, takes the flag.
pub(super) fn tests_protected() -> bool {
    crate::launch::args().iter().any(|argument| argument == PROTECTED_FLAG) && (crate::WINDOWLESS || is_check_copy())
}

/// Whether this copy was started apart from the person's, with a data folder and a socket of its own.
fn is_check_copy() -> bool {
    let arguments = crate::launch::args();
    arguments.iter().any(|argument| argument.starts_with("--agent-socket="))
        && crate::session::runtime_suffix(arguments).is_some()
}

/// Waits while the person types or drags in OpenArc, so an agent's click does not land in the middle.
async fn wait_for_person(cx: &AsyncApp) -> Result<(), String> {
    let start = Instant::now();
    // What an agent holds is not the person's drag.
    while cx.update(|cx| {
        cx.has_active_drag() && HELD.get().is_none()
            || cx.active_window().is_some() && crate::platform::person_is_typing()
    }) {
        if start.elapsed() > PERSON_LIMIT {
            return Err("The person is typing or dragging in OpenArc. Try again when they stop.".into());
        }
        sleep(cx, 100).await;
    }
    Ok(())
}

async fn act(cx: &AsyncApp, method: &str, params: &Params, caller: Option<&Caller>) -> Answer {
    if HELD.get().is_some() && !["ui.move", "ui.drop", "ui.press", "ui.resize"].contains(&method) {
        return Err("The button is still down: ui move, then ui drop.".into());
    }
    wait_for_person(cx).await?;
    let (before, system_before) = cx.update(|cx| {
        let view = windows::agent_windows(cx).first().and_then(|handle| handle.entity(cx).ok());
        if let (Some(view), Some(caller)) = (view, caller) {
            crate::agent::show_presence(view.entity_id(), caller, cx);
        }
        (views(&read(cx)), system_windows(cx))
    });
    ACTING.set(Some(Instant::now() + ACTION_LIMIT));
    let result = run(cx, method, params).await;
    if method != "ui.hover" && !flag(params, "where") {
        POINTS_IN.set(None);
    }
    let mut result = match result {
        Ok(result) => result,
        Err(error) => {
            ACTING.set(None);
            return Err(error);
        }
    };
    if flag(params, "where") {
        // A check's own click follows, and what it opens is the command's doing, as after `ui click`.
        if !is_check_copy() {
            ACTING.set(None);
        }
        return Ok(result.into());
    }
    if params.get("changes").and_then(Value::as_bool) == Some(false) {
        return Ok(result.into());
    }
    let (after, still) = settle(cx, SETTLE_LIMIT, Some(&before), false).await;
    ACTING.set(None);
    cx.update(|cx| note_shown(&after, cx));
    let mut changes = report::changes(
        core::outline(&before, true, false),
        core::outline(&after, true, false),
        report::changes_budget(),
    );
    for line in cx.update(system_windows).iter().filter(|line| !system_before.contains(line)) {
        let line = line.replacen('-', "+", 1);
        changes = if changes == report::NO_CHANGES { line } else { format!("{changes}\n{line}") };
    }
    if !still {
        changes += "\n(still changing)";
    }
    result.insert("changes".into(), changes.into());
    Ok(result.into())
}

async fn run(cx: &AsyncApp, method: &str, params: &Params) -> Result<Map<String, Value>, String> {
    let mut result = Map::new();
    result.insert("input".into(), "in-app".into());
    if method == "ui.press" {
        let key = required(params, "key")?;
        cx.update(|cx| {
            let handle = match text(params, "target") {
                Some(target) => {
                    let reads = chosen(read(cx), params)?;
                    let (window, _) = located(&reads, target, cx)?;
                    reads[window].handle
                }
                // A tooltip never has the keys, though it is the window in front while it shows or fades.
                None => chosen(read(cx), params)?
                    .iter()
                    .find(|read| !crate::ui::tooltip::is_tooltip(read.handle))
                    .map(|read| read.handle)
                    .ok_or("OpenArc has no window.")?,
            };
            let key = keystroke(key)?;
            let held = key.modifiers.control && flag(params, "hold");
            CONTROL_HELD.set(held.then(Instant::now));
            press(handle, &key, cx)?;
            if key.modifiers.modified() && !flag(params, "hold") {
                release(handle, cx);
            }
            Ok::<_, String>(())
        })?;
        result.insert("pressed".into(), key.into());
        return Ok(result);
    }
    match method {
        "ui.move" | "ui.drop" => {
            let held = HELD.get().ok_or("No button is down: ui drag --hold comes first.")?;
            if method == "ui.move" {
                let to = required(params, "to")?;
                let end = cx.update(|cx| end_of_drag(held.handle, held.point, to, params, cx))?;
                drag_on(cx, held, end).await?;
            } else {
                let_go(cx)?;
            }
            return Ok(result);
        }
        "ui.resize" => {
            cx.update(|cx| resize(params, cx))?;
            return Ok(result);
        }
        _ => {}
    }
    let target = required(params, "target")?;
    let aim = if place::is_area(target) {
        if target != "sidebar" && !["ui.hover", "ui.scroll", "ui.drag"].contains(&method) {
            return Err("Only the pointer goes there: `openarc click` and the like act in the page.".into());
        }
        cx.update(|cx| {
            let place = place::of(&chosen(read(cx), params)?, target, cx)?;
            let point = place::point_in(place.bounds, params);
            Ok::<_, String>(Aim { handle: place.handle, protects: true, node: NodeId(0), title: place.title, point })
        })?
    } else {
        // Where in it a drag ends is the other control's.
        let at = if method == "ui.drag" { None } else { place::at(params) };
        into_view(cx, &Goal::Named { params, target, at }, !["ui.hover", "ui.scroll"].contains(&method)).await?
    };
    let title = aim.title.clone();
    let modifiers = match text(params, "with") {
        Some(names) => keystroke(&format!("{names}+a"))?.modifiers,
        None => Modifiers::default(),
    };
    if flag(params, "where") {
        return cx.update(|cx| place(&aim, cx));
    }
    match method {
        "ui.click" => click(cx, &aim, MouseButton::Left, 1, modifiers)?,
        "ui.dblclick" => {
            click(cx, &aim, MouseButton::Left, 1, modifiers)?;
            // A person's second click comes some frames after the first: what the first one started has the keyboard
            // where it belongs by then.
            cx.background_executor().timer(DOUBLE_CLICK).await;
            click(cx, &aim, MouseButton::Left, 2, modifiers)?;
        }
        "ui.rclick" => click(cx, &aim, MouseButton::Right, 1, modifiers)?,
        "ui.hover" => {
            POINTS_IN.set(Some(aim.handle.window_id()));
            // One pointer: the window it was in last loses it, if that one is still there.
            if let Some(last) = HOVERED.replace(Some(aim.handle)).filter(|last| *last != aim.handle) {
                cx.update(|cx| send(last, moved(point(px(-1.), px(-1.)), None), cx)).ok();
            }
            // From outside the window, so that a control its pointer already rests on takes the hover again.
            cx.update(|cx| send(aim.handle, moved(point(px(-1.), px(-1.)), None), cx))?;
            cx.update(|cx| send(aim.handle, moved(aim.point, None), cx))?;
        }
        "ui.scroll" if params.contains_key("fingers") => {
            let (dx, dy) = place::pair(params, "fingers").ok_or("ui scroll needs two numbers, such as 200,0.")?;
            swipe(cx, &aim, point(px(dx), px(dy))).await?;
        }
        "ui.scroll" => {
            let dy = params.get("dy").and_then(Value::as_f64).unwrap_or(400.) as f32;
            cx.update(|cx| send(aim.handle, wheel(aim.point, dy), cx))?;
        }
        "ui.drag" => {
            let end = cx.update(|cx| end_of_drag(aim.handle, aim.point, required(params, "to")?, params, cx))?;
            drag(cx, &aim, end, modifiers, flag(params, "hold")).await?;
        }
        "ui.fill" => fill(cx, &aim, params.get("text").and_then(Value::as_str).unwrap_or_default())?,
        _ => return Err(format!("Unknown command {method}.")),
    }
    result.insert("target".into(), title.into());
    Ok(result)
}

/// What an action looks for, each time it reads the interface.
enum Goal<'a> {
    /// The control `openarc ui` names.
    Named {
        params: &'a Params,
        target: &'a str,
        /// The part of it to act on, as shares of its width and height; its middle unless told.
        at: Option<(f32, f32)>,
    },
    /// A control of a window the app's own code knows, a private one too.
    Known(&'a Known),
}

/// See [`press_known`].
pub(crate) struct Known {
    pub handle: AnyWindowHandle,
    /// What the control is called in a refusal.
    pub name: String,
    pub find: Box<dyn Fn(&[UiControl]) -> Option<usize>>,
}

impl Goal<'_> {
    fn find(&self, cx: &mut App) -> Result<(Read, usize), String> {
        match self {
            Self::Named { params, target, .. } => {
                let mut reads = chosen(read(cx), params)?;
                let (window, index) = located(&reads, target, cx)?;
                Ok((reads.swap_remove(window), index))
            }
            Self::Known(known) => {
                let read = read_window(known.handle, false, cx).ok_or("The window closed.")?;
                let index =
                    (known.find)(&read.window.controls).ok_or_else(|| format!("{} does not show.", known.name))?;
                Ok((read, index))
            }
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Named { target, .. } => target,
            Self::Known(known) => &known.name,
        }
    }
}

/// Clicks a control for the control file (`OPENARC_SHELL_CONTROL`), as `openarc ui click` does: scrolled into view,
/// refused when something covers it, pressed with the window's own mouse events. It reaches private windows and what
/// is kept for the person, since whoever wrote the file started the app. False when the window has no such control.
pub(crate) async fn press_known(cx: &AsyncApp, known: &Known) -> Result<bool, String> {
    let shows = || {
        cx.update(|cx| {
            read_window(known.handle, false, cx).is_some_and(|read| (known.find)(&read.window.controls).is_some())
        })
    };
    if !shows() {
        return Ok(false);
    }
    let aim = match into_view(cx, &Goal::Known(known), true).await {
        Ok(aim) => aim,
        // It left meanwhile, as a row of a sidebar sliding away.
        Err(_) if !shows() => return Ok(false),
        Err(error) => return Err(error),
    };
    click(cx, &aim, MouseButton::Left, 1, Modifiers::default())?;
    Ok(true)
}

/// Where a command acts: a point a click there reaches the target at.
struct Aim {
    handle: AnyWindowHandle,
    protects: bool,
    node: NodeId,
    title: String,
    point: Point<Pixels>,
}

/// Where in its window an action would land, in points from the window's top left, and where that window is
/// among all the displays, from the primary one's top left.
fn place(aim: &Aim, cx: &mut App) -> Result<Map<String, Value>, String> {
    let (title, origin, extent, scale) = aim
        .handle
        .update(cx, |_, window, cx| {
            let origin = crate::ui::window::screen_frames::global_point(window, Point::default(), cx);
            (window.window_title(), origin, window.bounds().size, window.scale_factor())
        })
        .map_err(|_| "The window closed.".to_owned())?;
    let number = |value: Pixels| Value::from(f64::from(f32::from(value)));
    Ok(Map::from_iter([
        ("target".to_owned(), aim.title.clone().into()),
        ("window".to_owned(), title.into()),
        ("x".to_owned(), number(aim.point.x)),
        ("y".to_owned(), number(aim.point.y)),
        ("left".to_owned(), number(origin.x)),
        ("top".to_owned(), number(origin.y)),
        ("width".to_owned(), number(extent.width)),
        ("height".to_owned(), number(extent.height)),
        ("scale".to_owned(), f64::from(scale).into()),
    ]))
}

/// Finds the target and a point on it, refusing one kept for the person or covered by another, and a disabled one when
/// the action `presses` it; `None` when its container scrolled it away.
fn aim_at(goal: &Goal<'_>, presses: bool, cx: &mut App) -> Result<Option<Aim>, String> {
    let (read, index) = goal.find(cx)?;
    let control = &read.window.controls[index];
    if control.person_only {
        return Err(core::person_only_refusal(&control.title()));
    }
    if presses && control.states.contains(&"disabled") {
        return Err(format!("{} is disabled.", control.title()));
    }
    let (node, _, place) = read.nodes[index];
    let place = place.ok_or_else(|| format!("{} has no place in its window.", control.title()))?;
    if is_empty(place.visible) {
        return Ok(None);
    }
    // A menu open over the window takes the first click elsewhere, as it does a person's: it closes.
    if read.handle.downcast::<MenuPanel>().is_none() && popup_menu::is_open() {
        popup_menu::dismiss_shown(cx);
    }
    let point = match goal {
        Goal::Named { at: Some(at), .. } => place::share_of(place.visible, *at),
        _ => place.visible.center(),
    };
    check_reach(&read, index, point, cx)?;
    Ok(Some(Aim { handle: read.handle, protects: read.protects, node, title: control.title(), point }))
}

/// Refuses unless a click at `point` reaches the control, and nothing kept for the person on the way.
fn check_reach(read: &Read, index: usize, point: Point<Pixels>, cx: &mut App) -> Result<(), String> {
    let control = &read.window.controls[index];
    let hits =
        read.handle.update(cx, |_, window, _| window.a11y_hits(point)).map_err(|_| "The window closed.".to_owned())?;
    let index_of = |node: NodeId| read.nodes.iter().position(|(other, ..)| *other == node);
    let within = |mut inner: Option<usize>, outer: usize| {
        while let Some(at) = inner {
            if at == outer {
                return true;
            }
            inner = read.nodes[at].1;
        }
        false
    };
    // The front element there is the target or something in it. One that takes no click itself (a text) leaves it to
    // what holds it.
    let front = hits.first().and_then(|hit| index_of(hit.node));
    let takes_pointer = read.nodes[index].2.is_some_and(|place| place.takes_pointer);
    if !within(front, index) && (takes_pointer || front.is_some_and(|front| !within(Some(index), front))) {
        let over =
            front.map_or_else(|| "something without a name".to_owned(), |over| read.window.controls[over].title());
        return Err(format!("{}{COVERED}{over}.", control.title()));
    }
    let protected = read.protects
        && hits.iter().any(|hit| {
            hit.person_only || index_of(hit.node).is_some_and(|index| read.window.controls[index].person_only)
        });
    if protected { Err(core::person_only_refusal(&control.title())) } else { Ok(()) }
}

/// Aims at the target once it stands still, first turning the wheel over its container while that keeps it out of view.
async fn into_view(cx: &AsyncApp, goal: &Goal<'_>, presses: bool) -> Result<Aim, String> {
    let start = Instant::now();
    let mut last: Option<Point<Pixels>> = None;
    let mut turns = 0;
    while turns < SCROLL_TRIES {
        match cx.update(|cx| aim_at(goal, presses, cx)) {
            Ok(Some(aim)) => {
                // What slides in, or is covered by what slides out, would miss a click aimed at where it was.
                if last.replace(aim.point) == Some(aim.point) || start.elapsed() > CHANGE_LIMIT {
                    return Ok(aim);
                }
                sleep(cx, 16).await;
                continue;
            }
            Err(error) if error.contains(COVERED) && start.elapsed() < CHANGE_LIMIT => {
                sleep(cx, 16).await;
                continue;
            }
            outcome => drop(outcome?),
        }
        turns += 1;
        let turned = cx.update(|cx| {
            let (read, index) = goal.find(cx)?;
            let bounds = read.nodes[index].2.map(|place| place.bounds).unwrap_or_default();
            // The nearest container still in view, else the window's middle at the target's column.
            let mut container = read.nodes[index].1;
            let mut view = Bounds { origin: Point::default(), size: read.bounds.size };
            while let Some(at) = container {
                let (_, outer, place) = read.nodes[at];
                if let Some(place) = place.filter(|place| !is_empty(place.visible)) {
                    view = place.visible;
                    break;
                }
                container = outer;
            }
            let middle = point(bounds.center().x.clamp(view.left(), view.right()), view.center().y);
            let distance = f32::from(bounds.center().y - view.center().y);
            send(read.handle, wheel(middle, -distance), cx)?;
            Ok::<_, String>(())
        });
        turned?;
        sleep(cx, 16).await;
    }
    let name = goal.name();
    Err(format!("{name} is scrolled out of view and turning the wheel there does not bring it back."))
}

fn send(handle: AnyWindowHandle, event: PlatformInput, cx: &mut App) -> Result<(), String> {
    let before = CLICKS.replace(true);
    let sent = handle.update(cx, |_, window, cx| {
        window.dispatch_event(event, cx);
    });
    CLICKS.set(before);
    sent.map_err(|_| "The window closed.".to_owned())
}

/// A two-finger scroll on a trackpad: the fingers come down, move in steps with frames between, and lift.
async fn swipe(cx: &AsyncApp, aim: &Aim, by: Point<Pixels>) -> Result<(), String> {
    const STEPS: usize = 10;
    let step = by * (1. / STEPS as f32);
    let phases = std::iter::once((TouchPhase::Started, Point::default()))
        .chain(std::iter::repeat_n((TouchPhase::Moved, step), STEPS))
        .chain([(TouchPhase::Ended, Point::default())]);
    for (touch_phase, delta) in phases {
        let delta = ScrollDelta::Pixels(delta);
        let event = ScrollEvent { position: aim.point, delta, touch_phase, ..ScrollEvent::default() };
        cx.update(|cx| draw(aim.handle, cx).and_then(|()| send(aim.handle, PlatformInput::Scroll(event), cx)))?;
        sleep(cx, 16).await;
    }
    Ok(())
}

fn resize(params: &Params, cx: &mut App) -> Result<(), String> {
    let reads = chosen(read(cx), params)?;
    let handle = place::browser(&reads).ok_or("OpenArc has no window.")?.handle;
    let id = handle.window_id();
    let size = place::pair(params, "size").map(|(width, height)| gpui::size(px(width), px(height)));
    handle
        .update(cx, |_, window, _| {
            let mut bounds = window.bounds();
            let before = SIZE_BEFORE.get().filter(|(window, _)| *window == id).map_or(bounds.size, |(_, size)| size);
            SIZE_BEFORE.set(size.map(|_| (id, before)));
            bounds.size = size.unwrap_or(before);
            window.set_bounds(bounds, None);
        })
        .map_err(|_| "The window closed.".to_owned())
}

fn moved(position: Point<Pixels>, pressed_button: Option<MouseButton>) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button, modifiers: Modifiers::default() })
}

fn wheel(position: Point<Pixels>, dy: f32) -> PlatformInput {
    PlatformInput::Scroll(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..ScrollEvent::default()
    })
}

/// The pointer comes, the button goes down and up, and the pointer goes back to where the person's is. Each step ends
/// its update and draws, as frames pass between a person's.
fn click(
    cx: &AsyncApp,
    aim: &Aim,
    button: MouseButton,
    click_count: usize,
    modifiers: Modifiers,
) -> Result<(), String> {
    let pointer = cx
        .update(|cx| aim.handle.update(cx, |_, window, _| window.mouse_position()))
        .map_err(|_| "The window closed.".to_owned())?;
    cx.update(|cx| send(aim.handle, moved(aim.point, None), cx))?;
    // What the pointer uncovered there (a row's button, a panel) takes the click, not the control the agent named.
    if click_count == 1 && aim.node != NodeId(0) {
        cx.update(|cx| still_there(aim, cx))?;
    }
    cx.update(|cx| aim.handle.update(cx, |_, window, _| crate::platform::note_click(window))).ok();
    // A person's click brings its window forward.
    cx.update(|cx| cx.global_mut::<Agents>().service.ui.recent.raise(aim.handle.window_id()));
    if let Some(browser) = aim.handle.downcast::<BrowserWindow>() {
        cx.update(|cx| browser.update(cx, |view, _, cx| view.leave_command_bar_popup(cx))).ok();
    }
    let position = aim.point;
    let down = MouseDownEvent { button, position, modifiers, click_count, first_mouse: false };
    cx.update(|cx| send(aim.handle, PlatformInput::MouseDown(down), cx))?;
    let up = PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count });
    // The press may close the window itself.
    if cx.update(|cx| draw(aim.handle, cx).and_then(|()| send(aim.handle, up, cx))).is_err() {
        return Ok(());
    }
    cx.update(|cx| send(aim.handle, moved(pointer, None), cx)).ok();
    Ok(())
}

fn draw(handle: AnyWindowHandle, cx: &mut App) -> Result<(), String> {
    handle
        .update(cx, |_, window, cx| {
            window.draw_a11y_tree(cx);
        })
        .map_err(|_| "The window closed.".to_owned())
}

/// Whether a click still reaches the target after the pointer came over it, and nothing kept for the person.
fn still_there(aim: &Aim, cx: &mut App) -> Result<(), String> {
    let read = read_window(aim.handle, aim.protects, cx).ok_or("The window closed.")?;
    let index = read
        .nodes
        .iter()
        .position(|(node, ..)| *node == aim.node)
        .ok_or_else(|| format!("{} went away as the pointer came over it.", aim.title))?;
    check_reach(&read, index, aim.point, cx)
}

/// `40,-12`
fn offset(text: &str) -> Option<(f32, f32)> {
    let (dx, dy) = text.split_once(',')?;
    Some((dx.trim().parse().ok()?, dy.trim().parse().ok()?))
}

/// Where a drag from `start` ends: an offset from there, or a control, the page or the window.
fn end_of_drag(
    handle: AnyWindowHandle,
    start: Point<Pixels>,
    to: &str,
    params: &Params,
    cx: &mut App,
) -> Result<Point<Pixels>, String> {
    if let Some((dx, dy)) = offset(to) {
        return Ok(start + point(px(dx), px(dy)));
    }
    let place = place::of(&chosen(read(cx), params)?, to, cx)?;
    if is_empty(place.bounds) {
        return Err(format!("{to} is out of view."));
    }
    if place.handle != handle {
        return Err("A drag stays in one window.".into());
    }
    Ok(place::point_in(place.bounds, params))
}

/// Presses at the target and moves to `end`; lets go there unless `hold`.
async fn drag(cx: &AsyncApp, aim: &Aim, end: Point<Pixels>, modifiers: Modifiers, hold: bool) -> Result<(), String> {
    let start = aim.point;
    cx.update(|cx| send(aim.handle, moved(start, None), cx))?;
    let down =
        MouseDownEvent { button: MouseButton::Left, position: start, modifiers, click_count: 1, first_mouse: false };
    cx.update(|cx| send(aim.handle, PlatformInput::MouseDown(down), cx))?;
    let held = Held { handle: aim.handle, point: start, modifiers, since: Instant::now() };
    HELD.set(Some(held));
    drag_on(cx, held, end).await?;
    if !hold {
        return let_go(cx);
    }
    cx.spawn(async move |cx| {
        sleep(cx, HOLD_LIMIT.as_millis() as u64).await;
        if HELD.get().is_some_and(|now| now.since == held.since) {
            let_go(cx).ok();
        }
    })
    .detach();
    Ok(())
}

/// Moves what is held to `end` in steps with frames between, as dragging rows makes room for them.
async fn drag_on(cx: &AsyncApp, held: Held, end: Point<Pixels>) -> Result<(), String> {
    const STEPS: usize = 12;
    for step in 1..=STEPS {
        sleep(cx, 8).await;
        let position = held.point + (end - held.point) * (step as f32 / STEPS as f32);
        let event = MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers: held.modifiers };
        let moved =
            cx.update(|cx| draw(held.handle, cx).and_then(|()| send(held.handle, PlatformInput::MouseMove(event), cx)));
        if moved.is_err() {
            HELD.set(None);
        }
        moved?;
    }
    HELD.set(Some(Held { point: end, ..held }));
    sleep(cx, 16).await;
    Ok(())
}

fn let_go(cx: &AsyncApp) -> Result<(), String> {
    let Some(Held { handle, point: position, modifiers, .. }) = HELD.take() else { return Ok(()) };
    let up = MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 };
    cx.update(|cx| draw(handle, cx).and_then(|()| send(handle, PlatformInput::MouseUp(up), cx)))
}

/// Clicks into the field, selects what is in it and types over it.
fn fill(cx: &AsyncApp, aim: &Aim, words: &str) -> Result<(), String> {
    click(cx, aim, MouseButton::Left, 1, Modifiers::default())?;
    cx.update(|cx| {
        let read = read_window(aim.handle, aim.protects, cx).ok_or("The window closed.")?;
        let focused = read.window.controls.iter().position(|control| control.states.contains(&"focused"));
        let takes_text = focused.is_some_and(|index| {
            ["textbox", "searchbox", "combobox"].contains(&read.window.controls[index].role.as_str())
                || read.nodes[index].0 == aim.node
        });
        if !takes_text {
            return Err(format!("{} takes no text.", aim.title));
        }
        let select_all = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };
        let parse = |key: &'static str| Keystroke::parse(key).map_err(|error| error.to_string());
        press(aim.handle, &parse(select_all)?, cx)?;
        if words.is_empty() {
            return press(aim.handle, &parse("backspace")?, cx);
        }
        // A line at once, as pasted: a field that acts on each change (Find) sees the words, not every beginning.
        for (index, line) in words.split('\n').enumerate() {
            if index > 0 {
                press(aim.handle, &parse("shift-enter")?, cx)?;
            }
            if !line.is_empty() {
                let text = Keystroke { key_char: Some(line.to_owned()), ..Keystroke::default() };
                press(aim.handle, &text, cx)?;
            }
        }
        Ok(())
    })
}

/// Sends a key to the window unless the keyboard is in something kept for the person.
fn press(handle: AnyWindowHandle, key: &Keystroke, cx: &mut App) -> Result<(), String> {
    let read = read_window(handle, !tests_protected(), cx).ok_or("The window closed.")?;
    let focused = read.window.controls.iter().find(|control| control.states.contains(&"focused"));
    let marked = handle.update(cx, |_, window, _| window.a11y_focus_is_person_only()).unwrap_or(false);
    // A question kept for the person takes its keys (Return, Escape) wherever the keyboard is in its window.
    let decides = key.key == "enter" || key.key == "escape";
    let question = read.window.controls.iter().find(|control| {
        control.person_only
            && (control.role == "dialog" || decides && control.role == "group" && core::is_person_only(&control.id))
    });
    let kept = question.or(focused.filter(|control| control.person_only));
    // Where the question has a window of its own, its browser window still takes the keys that answer it.
    if !tests_protected() && decides && handle.downcast::<BrowserWindow>().is_some() {
        let asks = |handle: &AnyWindowHandle| {
            handle.downcast::<PermissionPrompt>().is_some() || handle.downcast::<PasswordPrompt>().is_some()
        };
        for prompt in cx.windows().into_iter().filter(asks) {
            let read = read_window(prompt, true, cx);
            if let Some(control) =
                read.iter().flat_map(|read| &read.window.controls).find(|control| control.person_only)
            {
                return Err(core::person_only_refusal(&control.title()));
            }
        }
    }
    // Escape chooses nothing in a menu and only closes it. In a question it is an answer.
    let leaves_menu = key.key == "escape" && !key.modifiers.modified() && handle.downcast::<MenuPanel>().is_some();
    if !tests_protected() && !leaves_menu && (marked || kept.is_some()) {
        let control = kept.or(focused).map_or_else(|| "What has the keyboard".to_owned(), UiControl::title);
        return Err(core::person_only_refusal(&control));
    }
    let key = key.clone();
    handle
        .update(cx, |_, window, cx| {
            window.dispatch_keystroke(key.clone(), cx);
            window.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: key }), cx);
        })
        .map_err(|_| "The window closed.".to_owned())
}

/// Lets go of the modifiers a key was pressed with, which is what ends the tab switcher.
fn release(handle: AnyWindowHandle, cx: &mut App) {
    let event = gpui::ModifiersChangedEvent::default();
    // The key may have closed the window.
    handle
        .update(cx, |_, window, cx| {
            window.dispatch_event(PlatformInput::ModifiersChanged(event), cx);
        })
        .ok();
}

/// `Shift+Tab`, `Meta+K`, `ArrowDown`, as `openarc press` names keys, or GPUI's `cmd-k`.
fn keystroke(text: &str) -> Result<Keystroke, String> {
    let mut parts: Vec<&str> = text.split('+').collect();
    let mut names = Vec::new();
    let key = parts.pop().filter(|key| !key.is_empty()).unwrap_or("+");
    for part in parts.into_iter().filter(|part| !part.is_empty()) {
        names.push(match part.to_lowercase().as_str() {
            "shift" => "shift",
            "control" | "ctrl" => "ctrl",
            "alt" | "option" => "alt",
            "meta" | "command" | "cmd" => "cmd",
            // The platform's own shortcut key.
            "mod" => {
                if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                }
            }
            _ => return Err(format!("{part} is not a modifier: use Shift, Control, Alt, Meta or Mod.")),
        });
    }
    let lower = key.to_lowercase();
    let key = match lower.as_str() {
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "return" => "enter",
        "esc" => "escape",
        " " => "space",
        other => other,
    };
    let written = names.iter().copied().chain([key]).collect::<Vec<_>>().join("-");
    Keystroke::parse_with_os(&written, os()).map_err(|error| error.to_string())
}

fn os() -> gpui::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else if cfg!(windows) {
        gpui::OperatingSystem::Windows
    } else {
        gpui::OperatingSystem::Linux
    }
}

// MARK: - Pictures and coverage

/// A picture of a window's own interface (the page is the engine's and is not in it: `openarc screenshot` takes it).
fn screenshot(params: &Params, cx: &mut App) -> Answer {
    let reads = chosen(read(cx), params)?;
    let (window, element) = match text(params, "target") {
        Some(target) => located(&reads, target, cx).map(|(window, index)| (window, Some(index)))?,
        None => (0, None),
    };
    let read = reads.get(window).ok_or("OpenArc has no window open.")?;
    let (mut picture, scale) = read
        .handle
        .update(cx, |_, window, _| {
            let picture =
                window.render_to_image().map_err(|error| format!("The window could not be drawn: {error}."))?;
            let mut picture = crate::ui::rgba_picture(picture).ok_or("The window could not be drawn.")?;
            flatten(&mut picture, window.appearance());
            Ok::<_, String>((picture, window.scale_factor()))
        })
        .map_err(|_| "The window closed.".to_owned())??;
    if flag(params, "annotate") {
        for (control, (_, _, place)) in read.window.controls.iter().zip(&read.nodes) {
            if let Some(place) = place.filter(|place| !control.reference.is_empty() && !is_empty(place.visible)) {
                annotate(&mut picture, place.visible, scale, &control.reference);
            }
        }
        note_shown(&[read.window.clone()], cx);
    }
    if let Some(place) = element.and_then(|index| read.nodes[index].2) {
        if is_empty(place.visible) {
            return Err("It is scrolled out of view.".into());
        }
        let [x, y, width, height] = pixels(place.visible, scale);
        picture = image::imageops::crop_imm(&picture, x, y, width, height).to_image();
    }
    let path = output_path(params, "png");
    picture.save(&path).map_err(|error| format!("{path} could not be written: {error}."))?;
    let mut answer =
        json!({"path": path, "width": picture.width(), "height": picture.height(), "window": read.window.title});
    if flag(params, "includeData") {
        let bytes = std::fs::read(&path).map_err(|error| format!("{path} could not be read: {error}."))?;
        answer["data"] = openarc_core::base64::encode(&bytes).into();
    }
    Ok(answer)
}

/// Lays the picture on a plain background: where the system draws the window's own (the Mac's blur and Space theme)
/// GPUI leaves it clear.
fn flatten(picture: &mut image::RgbaImage, appearance: gpui::WindowAppearance) {
    let dark = matches!(appearance, gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
    let under = if dark { 44 } else { 226 };
    for pixel in picture.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        for channel in 0..3 {
            pixel[channel] = ((u32::from(pixel[channel]) * alpha + under * (255 - alpha)) / 255) as u8;
        }
        pixel[3] = 255;
    }
}

fn pixels(bounds: Bounds<Pixels>, scale: f32) -> [u32; 4] {
    let edge = |value: Pixels| (f32::from(value) * scale).round().max(0.) as u32;
    let (x, y) = (edge(bounds.left()), edge(bounds.top()));
    [x, y, edge(bounds.right()).saturating_sub(x).max(1), edge(bounds.bottom()).saturating_sub(y).max(1)]
}

/// Digits and `u`, 3 by 5, a row in three bits each.
const GLYPHS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [0, 5, 5, 5, 7],
];

/// Draws a control's outline and its ref on a tag at its top left.
fn annotate(picture: &mut image::RgbaImage, bounds: Bounds<Pixels>, scale: f32, reference: &str) {
    const INK: image::Rgba<u8> = image::Rgba([255, 255, 255, 255]);
    const FILL: image::Rgba<u8> = image::Rgba([214, 38, 74, 255]);
    let [left, top, width, height] = pixels(bounds, scale);
    let mut put = |x: u32, y: u32, color| {
        if x < picture.width() && y < picture.height() {
            picture.put_pixel(x, y, color);
        }
    };
    let line = (scale.round() as u32).max(1);
    for x in left..left + width {
        for offset in 0..line.min(height) {
            put(x, top + offset, FILL);
            put(x, top + height - 1 - offset, FILL);
        }
    }
    for y in top..top + height {
        for offset in 0..line.min(width) {
            put(left + offset, y, FILL);
            put(left + width - 1 - offset, y, FILL);
        }
    }
    let dot = line + 1;
    let tag = reference.chars().count() as u32 * 4 * dot + dot;
    for x in left..left + tag {
        for y in top..top + 7 * dot {
            put(x, y, FILL);
        }
    }
    for (index, character) in reference.chars().enumerate() {
        let glyph = GLYPHS[character.to_digit(10).map_or(10, |digit| digit as usize)];
        for (row, bits) in glyph.into_iter().enumerate() {
            for column in (0..3).filter(|column| bits & (4 >> column) != 0) {
                let x = left + dot + (index as u32 * 4 + column) * dot;
                let y = top + dot + row as u32 * dot;
                (0..dot * dot).for_each(|at| put(x + at % dot, y + at / dot, INK));
            }
        }
    }
}

/// What takes a click and no agent can name: elements without a role or a name.
fn coverage(params: &Params, cx: &mut App) -> Answer {
    let reads = chosen(read(cx), params)?;
    let mut lines = Vec::new();
    let mut named = 0;
    for read in &reads {
        named += read.window.controls.iter().filter(|control| !control.reference.is_empty()).count();
        for control in &read.window.controls {
            // A splitter says what it is by its role, and where it stands by its value.
            let says_itself = control.role == "splitter" && control.value.is_some();
            if !control.reference.is_empty() && control.name.is_empty() && !says_itself {
                lines.push(format!("{}: {} has no name", read.window.title, control.title()));
            }
        }
        let missing =
            read.handle.update(cx, |_, window, _| window.a11y_unnamed_controls().to_vec()).unwrap_or_default();
        for control in missing {
            let bounds = control.bounds;
            let place = control.source_location.map(|place| format!(" at {place}")).unwrap_or_default();
            lines.push(format!(
                "{}: {} has no role, {:.0},{:.0} {:.0}×{:.0}{place}",
                read.window.title,
                control.element_id.as_deref().unwrap_or("an element without an id"),
                f32::from(bounds.left()),
                f32::from(bounds.top()),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            ));
        }
    }
    Ok(json!({"named": named, "unnamed": lines.len(), "list": lines}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_as_for_pages() {
        let key = |text: &str| keystroke(text).unwrap();
        assert_eq!(key("Shift+Tab"), Keystroke::parse("shift-tab").unwrap());
        assert_eq!(key("ArrowDown"), Keystroke::parse("down").unwrap());
        assert_eq!(key("Meta+K"), Keystroke::parse("cmd-k").unwrap());
        assert_eq!(key("Escape"), Keystroke::parse("escape").unwrap());
        assert!(keystroke("Hyper+K").is_err());
    }

    #[test]
    fn what_opens_over_a_window_does_not_move_the_windows_numbers() {
        let mut refs = Refs::default();
        let [bar, browser, menu, settings] = [1u64, 2, 3, 4].map(WindowId::from);
        assert_eq!(refs.window(bar, true), "p1");
        assert_eq!(refs.window(browser, false), "w1");
        assert_eq!(refs.window(menu, true), "p2");
        assert_eq!(refs.window(settings, false), "w2");
        assert_eq!(refs.window(browser, false), "w1");
    }

    #[test]
    fn windows_go_by_the_last_opened_or_clicked_where_the_system_orders_none() {
        let [browser, settings, bar] = [1u64, 2, 3].map(WindowId::from);
        let mut recent = Recent::default();
        recent.note(&[browser], [None, Some(browser)]);
        // In the order GPUI keeps them, which is not that of opening.
        recent.note(&[settings, browser], [None, Some(browser)]);
        assert_eq!(recent.order, [settings, browser]);
        recent.raise(browser);
        recent.note(&[settings, browser, bar], [None, Some(browser)]);
        assert_eq!(recent.order, [bar, browser, settings]);
        recent.note(&[settings, browser], [Some(settings), Some(browser)]);
        assert_eq!(recent.order, [settings, browser]);
    }

    #[test]
    fn keys_go_to_the_popup_with_the_field_and_not_to_a_notice() {
        // No order from the system: the bar opened over the browser window, then a notice without a field.
        let (notice, bar, browser) =
            (rank(false, None, false, 0, false), rank(false, None, true, 1, false), rank(false, None, true, 2, false));
        assert!(bar < browser && browser < notice);
        // An order without the pop-ups, and a menu over everything.
        assert!(rank(false, None, true, 4, false) < rank(false, Some(0), true, 0, false));
        assert!(rank(true, None, false, 9, false) < bar);
        // On the Mac a window left out of the order is hidden.
        assert!(rank(false, Some(5), true, 5, true) < rank(false, None, true, 0, true));
    }

    #[test]
    fn a_drag_ends_at_an_offset_or_a_control() {
        assert_eq!(offset("40,-12"), Some((40., -12.)));
        assert_eq!(offset("@u3"), None);
        assert_eq!(offset("button \"A, B\""), None);
    }
}

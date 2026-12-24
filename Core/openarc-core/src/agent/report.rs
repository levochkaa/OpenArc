//! What an agent reads after it acts, and how much of a page it reads at once: outlines fit a budget that keeps
//! what can be acted on first, and an action answers with the controls it added, changed and removed, so the agent
//! needs no second snapshot to go on.

use std::collections::{HashMap, HashSet};

use crate::import::foundation::characters;

/// The characters of a snapshot an agent reads by default; `--full` lifts it up to `MAXIMUM_LENGTH`.
pub const SNAPSHOT_BUDGET: usize = 12_000;
/// The characters of the outline that follows an action which loaded another page.
pub const PAGE_CHANGE_BUDGET: usize = 6_000;
/// The characters of the changes an action reports.
pub const CHANGES_BUDGET: usize = 4_000;

/// Childless sibling controls in a row that are all disabled fold into one line from this many.
const DISABLED_RUN: usize = 3;
/// Repeating sibling rows/items fold into a head + summary + tail from this many repetitions.
const REPEATED_RUN: usize = 30;
const REPEATED_HEAD: usize = 15;
const REPEATED_TAIL: usize = 5;
/// Added controls of one role in a row fold into one line from this many.
const ADDED_RUN: usize = 6;
/// Removed controls are listed one by one up to this many, then counted.
const REMOVED_LISTED: usize = 5;

/// Roles that frame what the controls mean, kept before plain text when an outline is cut.
const LANDMARK_ROLES: [&str; 10] =
    ["heading", "dialog", "alertdialog", "alert", "form", "navigation", "main", "table", "Iframe", "status"];

/// A line of an outline: `  - role "name" [ref=e3] value="…" [checked]`.
struct Line<'a> {
    text: &'a str,
    depth: usize,
    role: &'a str,
    name: Option<&'a str>,
    reference: Option<&'a str>,
    disabled: bool,
}

impl<'a> Line<'a> {
    fn read(text: &'a str) -> Self {
        let body = text.trim_start_matches(' ');
        let depth = (text.len() - body.len()) / 2;
        let item = body.strip_prefix("- ").unwrap_or(body);
        let role = item.split([' ', '"']).next().unwrap_or("");
        let name = item[role.len()..]
            .strip_prefix(" \"")
            .and_then(|rest| rest.find("\" ").or_else(|| rest.strip_suffix('"').map(str::len)).map(|end| &rest[..end]));
        let reference = item.find("[ref=").and_then(|start| {
            let rest = &item[start + 5..];
            rest.find(']').map(|end| &rest[..end])
        });
        Self { text, depth, role, name, reference, disabled: item.contains("[disabled]") }
    }

    /// 0 for what can be acted on, 1 for what frames it, 2 for the rest.
    fn priority(&self) -> u8 {
        if self.reference.is_some() {
            0
        } else if LANDMARK_ROLES.contains(&self.role) {
            1
        } else {
            2
        }
    }

    /// The line without its indent and list marker.
    fn item(&self) -> &'a str {
        let body = self.text.trim_start_matches(' ');
        body.strip_prefix("- ").unwrap_or(body)
    }
}

fn plural(role: &str, count: usize) -> String {
    if count == 1 {
        role.to_owned()
    } else if role.ends_with(['x', 's']) || role.ends_with("ch") {
        format!("{role}es")
    } else {
        format!("{role}s")
    }
}

fn quoted(name: Option<&str>) -> String {
    name.map_or_else(|| "unnamed".to_owned(), |name| format!("\"{name}\""))
}

/// Folds runs of disabled sibling controls with no children: `- 108 disabled buttons ("Seat 1A" … "Seat 30F")`.
fn fold_disabled(lines: &[&str]) -> Vec<String> {
    let parsed: Vec<Line> = lines.iter().map(|line| Line::read(line)).collect();
    let mut output = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < parsed.len() {
        let first = &parsed[index];
        let mut end = index;
        if first.disabled && first.reference.is_some() {
            while end + 1 < parsed.len() {
                let next = &parsed[end + 1];
                if next.depth != first.depth || next.role != first.role || !next.disabled {
                    break;
                }
                end += 1;
            }
        }
        // A run's last member must have no children of its own, or the fold would orphan them.
        let childless = parsed.get(end + 1).is_none_or(|next| next.depth <= first.depth);
        let count = end - index + 1;
        if count >= DISABLED_RUN && childless {
            output.push(format!(
                "{}- {count} disabled {} ({} … {})",
                "  ".repeat(first.depth),
                plural(first.role, count),
                quoted(first.name),
                quoted(parsed[end].name),
            ));
            index = end + 1;
        } else {
            output.push(first.text.to_owned());
            index += 1;
        }
    }
    output
}

/// Folds long runs of repeating childless sibling items (1-, 2- or 3-line role tuples at one depth) into the first
/// `REPEATED_HEAD`, one summary line with the hidden count and ref range, and the last `REPEATED_TAIL`.
fn fold_repeated(lines: &[String]) -> Vec<String> {
    if lines.len() < REPEATED_RUN {
        return lines.to_vec();
    }
    let parsed: Vec<Line> = lines.iter().map(|line| Line::read(line)).collect();
    let is_leaf = |idx: usize| parsed.get(idx + 1).is_none_or(|next| next.depth <= parsed[idx].depth);
    let mut output = Vec::with_capacity(lines.len());
    let mut index = 0;

    while index < parsed.len() {
        let depth = parsed[index].depth;
        let mut matched: Option<(usize, usize)> = None;
        for stride in 1..=3 {
            if index + stride * REPEATED_RUN > parsed.len() {
                continue;
            }
            // Every line in the first repetition must be a leaf at `depth`.
            if !(0..stride).all(|off| parsed[index + off].depth == depth && is_leaf(index + off)) {
                continue;
            }
            // Avoid collapsing a stride-2/3 pattern when stride-1 would match the same role.
            if stride > 1 && (1..stride).all(|off| parsed[index + off].role == parsed[index].role) {
                continue;
            }
            let mut reps = 1;
            while index + (reps + 1) * stride <= parsed.len() {
                let base = index + reps * stride;
                let same_tuple = (0..stride).all(|off| {
                    parsed[base + off].depth == depth
                        && is_leaf(base + off)
                        && parsed[base + off].role == parsed[index + off].role
                });
                if !same_tuple {
                    break;
                }
                reps += 1;
            }
            if reps >= REPEATED_RUN {
                matched = Some((stride, reps));
                break;
            }
        }
        if let Some((stride, reps)) = matched {
            let head_end = index + REPEATED_HEAD * stride;
            let tail_start = index + (reps - REPEATED_TAIL) * stride;
            let run_end = index + reps * stride;
            output.extend(lines[index..head_end].iter().cloned());

            let hidden_items = reps - REPEATED_HEAD - REPEATED_TAIL;
            let hidden_slice = &parsed[head_end..tail_start];
            let first_name = hidden_slice.iter().find_map(|l| l.name);
            let last_name = hidden_slice.iter().rev().find_map(|l| l.name);
            let first_ref = hidden_slice.iter().find_map(|l| l.reference);
            let last_ref = hidden_slice.iter().rev().find_map(|l| l.reference);
            let label = if stride == 1 { plural(parsed[index].role, hidden_items) } else { "items".to_owned() };
            let mut detail = Vec::new();
            if let (Some(a), Some(b)) = (first_name, last_name) {
                let short = |s: &str| {
                    let chars: Vec<char> = s.chars().collect();
                    if chars.len() > 36 {
                        format!("\"{}…\"", chars[..35].iter().collect::<String>())
                    } else {
                        format!("\"{s}\"")
                    }
                };
                detail.push(format!("{} … {}", short(a), short(b)));
            }
            if let (Some(a), Some(b)) = (first_ref, last_ref) {
                detail.push(format!("{a}…{b}"));
            }
            let suffix = if detail.is_empty() {
                String::new()
            } else {
                format!(" ({}; pass --full or use find)", detail.join("; "))
            };
            output.push(format!("{}- … {hidden_items} more {label}{suffix}", "  ".repeat(depth)));
            output.extend(lines[tail_start..run_end].iter().cloned());
            index = run_end;
        } else {
            output.push(lines[index].clone());
            index += 1;
        }
    }
    output
}

/// An outline cut to `limit` characters: runs of disabled controls fold into one line, long repeating lists fold
/// when budgeted, then what can be acted on stays first, then headings and other landmarks, then text, each kept in
/// page order. A last line says how much was left out and how to see it.
#[uniffi::export(name = "core_agent_budget")]
pub fn budget(text: String, limit: u32) -> String {
    let limit = limit as usize;
    let lines: Vec<&str> = text.split('\n').collect();
    let folded = fold_disabled(&lines);
    let folded = if (4_000..super::MAXIMUM_LENGTH).contains(&limit) { fold_repeated(&folded) } else { folded };
    let length: usize = folded.iter().map(|line| characters(line).len() + 1).sum();
    if length <= limit + 1 {
        return folded.join("\n");
    }
    let parsed: Vec<Line> = folded.iter().map(|line| Line::read(line)).collect();
    let mut kept = vec![false; parsed.len()];
    let mut used = 0;
    // Headings and other landmarks first, up to a fifth of the budget, as they say what the controls are for; then
    // the controls, then the rest of the landmarks, then text.
    for (priority, share) in [(1, limit / 5), (0, limit), (1, limit), (2, limit)] {
        for (index, line) in parsed.iter().enumerate() {
            if kept[index] || line.priority() != priority {
                continue;
            }
            let cost = characters(line.text).len() + 1;
            if used + cost > share.min(limit) {
                continue;
            }
            used += cost;
            kept[index] = true;
        }
    }
    let left_out = kept.iter().filter(|kept| !**kept).count();
    let controls_left_out = parsed.iter().zip(&kept).filter(|(line, kept)| !**kept && line.priority() == 0).count();
    let mut output: Vec<&str> =
        parsed.iter().zip(&kept).filter(|(_, kept)| **kept).map(|(line, _)| line.text).collect();
    let note = if controls_left_out > 0 {
        format!(
            "… {left_out} more lines left out, {controls_left_out} of them controls; snapshot one part with a ref or \
             a selector, or pass --full."
        )
    } else {
        format!("… {left_out} lines of text left out; `read` prints the page's text, or pass --full.")
    };
    output.push(&note);
    output.join("\n")
}

/// What [`changes`] says when nothing did.
pub const NO_CHANGES: &str = "(no visible changes)";

/// The controls an action added, changed and removed, from the `-i` outlines before and after it:
///
/// ```text
/// + textbox "Title" [ref=e21] [required]
/// ~ textbox "Date" [ref=e27] value="2026-11-09" (was value="2026-11-06")
/// + 48 options ("12:00 AM" … "11:30 PM"; e8…e55)
/// - 11 removed: e11 e12 e13 …
/// ```
///
/// A ref names one DOM node for as long as its page lives, so a ref on both sides is the same control.
#[uniffi::export(name = "core_agent_changes")]
pub fn changes(before: String, after: String, limit: u32) -> String {
    let old: Vec<Line> = before.split('\n').map(Line::read).filter(|line| line.reference.is_some()).collect();
    let new: Vec<Line> = after.split('\n').map(Line::read).filter(|line| line.reference.is_some()).collect();
    let old_by_ref: HashMap<&str, &Line> = old.iter().map(|line| (line.reference.unwrap_or(""), line)).collect();
    let new_refs: HashSet<&str> = new.iter().filter_map(|line| line.reference).collect();
    let mut output: Vec<String> = Vec::new();
    let mut added: Vec<&Line> = Vec::new();
    let flush = |added: &mut Vec<&Line>, output: &mut Vec<String>| {
        let mut index = 0;
        while index < added.len() {
            let role = added[index].role;
            let end = added[index..].iter().position(|line| line.role != role).map_or(added.len(), |at| index + at);
            if end - index >= ADDED_RUN {
                output.push(format!(
                    "+ {} {} ({} … {}; {}…{})",
                    end - index,
                    plural(role, end - index),
                    quoted(added[index].name),
                    quoted(added[end - 1].name),
                    added[index].reference.unwrap_or(""),
                    added[end - 1].reference.unwrap_or(""),
                ));
            } else {
                output.extend(added[index..end].iter().map(|line| format!("+ {}", line.item())));
            }
            index = end;
        }
        added.clear();
    };
    for line in &new {
        let reference = line.reference.unwrap_or("");
        match old_by_ref.get(reference) {
            None => added.push(line),
            Some(previous) => {
                flush(&mut added, &mut output);
                output.extend(changed(previous.item(), line.item()));
            }
        }
    }
    flush(&mut added, &mut output);
    let removed: Vec<&Line> = old.iter().filter(|line| !new_refs.contains(line.reference.unwrap_or(""))).collect();
    if removed.len() <= REMOVED_LISTED {
        output.extend(removed.iter().map(|line| format!("- {}", line.item())));
    } else {
        let refs: Vec<&str> = removed.iter().take(8).filter_map(|line| line.reference).collect();
        let more = if removed.len() > refs.len() { " …" } else { "" };
        output.push(format!("- {} removed: {}{more}", removed.len(), refs.join(" ")));
    }
    if output.is_empty() {
        return NO_CHANGES.to_owned();
    }
    let mut text = String::new();
    let mut used = 0;
    for (index, line) in output.iter().enumerate() {
        let cost = characters(line).len() + 1;
        if used + cost > limit as usize {
            text += &format!("… {} more changes; `snapshot -i` lists them all.", output.len() - index);
            return text;
        }
        used += cost;
        text += line;
        text.push('\n');
    }
    text.pop();
    text
}

/// The states and values after a line's role and name: `[ref=e1]`, `value="x"`, `[checked]`.
fn attributes(item: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = item;
    while let Some(start) = rest.find(['[', '=']) {
        if rest[start..].starts_with('[') {
            let Some(end) = rest[start..].find(']') else { break };
            found.push(&rest[start..=start + end]);
            rest = &rest[start + end + 1..];
        } else {
            // `key="value"`: the key runs back to the space before it, the value to the quote before a space or the end.
            let key = rest[..start].rfind(' ').map_or(0, |space| space + 1);
            let value = &rest[start + 1..];
            let Some(close) = value.strip_prefix('"').and_then(|inner| {
                inner.match_indices('"').find(|(at, _)| inner[at + 1..].is_empty() || inner[at + 1..].starts_with(' '))
            }) else {
                rest = &rest[start + 1..];
                continue;
            };
            let end = start + 1 + close.0 + 2;
            found.push(&rest[key..end]);
            rest = &rest[end..];
        }
    }
    found
}

/// Focus moves with every action; on its own it is no change.
fn without_focus(item: &str) -> String {
    item.replace(" [focused]", "")
}

/// `~ <after> (was <the states and values it had that it lost>)`; `None` when only focus moved.
fn changed(before: &str, after: &str) -> Option<String> {
    if without_focus(before) == without_focus(after) {
        return None;
    }
    let now = attributes(after);
    let lost: Vec<&str> = attributes(before)
        .into_iter()
        .filter(|attribute| *attribute != "[focused]" && !now.contains(attribute))
        .collect();
    Some(if lost.is_empty() { format!("~ {after}") } else { format!("~ {after} (was {})", lost.join(" ")) })
}

/// Starts watching the page under `window[key]`: DOM changes, and requests sent through `fetch` and
/// `XMLHttpRequest` until they finish. Run before an action, so the requests it sends count. The platform polls
/// `quiet_poll_script` from outside, as a hidden tab's own timers run late.
#[uniffi::export(name = "core_agent_quiet_watch_script")]
pub fn quiet_watch_script(key: String, capture_links: bool) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  if (window[{key}]) window[{key}].stop();
  const state = {{last: performance.now(), pending: 0, mutated: 0}};
  // An engine may acknowledge queued input before the page receives it. Start the quiet window
  // at the final release, even when no DOM change followed the press.
  const released = event => {{
    if (event.button !== 0 || !state.releases) return;
    state.releases--;
    state.last = performance.now();
  }};
  state.expectReleases = count => {{
    state.releases = count;
    if (count > 1) window.addEventListener('click', follow);
    window.addEventListener('mouseup', released, true);
  }};
  // Chromium handles the first navigation itself, preserving its referrer. For a double
  // click on the same link suppress just the second default action, not the DOM event.
  let nativeAnchor, nativeHref;
  // Let page handlers run first. Capture only ordinary web links, never form submissions.
  const follow = (event) => {{
    if (event.defaultPrevented || !event.cancelable || event.button !== 0) return;
    const a = event.composedPath().find(e => e instanceof HTMLAnchorElement);
    if (!a || a.hasAttribute('download') ||
        (a.target || document.querySelector('base[target]')?.target || '').toLowerCase() !== '_blank' ||
        !['https:', 'http:'].includes(a.protocol)) return;
    // Explicit opener relationships must be established by the engine, including
    // when other links are handed to the shell.
    if (!{capture_links} || a.relList.contains('opener')) {{
      if (nativeAnchor === a && nativeHref === a.href) event.preventDefault();
      nativeAnchor = a;
      nativeHref = a.href;
      if (!state.releases) window.removeEventListener('click', follow);
      return;
    }}
    // WebKit and Ladybird hand the link to the shell once.
    if (state.link && state.link !== a.href) return;
    event.preventDefault();
    state.link = a.href;
  }};
  if ({capture_links}) window.addEventListener('click', follow);
  const settled = () => {{ state.pending = Math.max(0, state.pending - 1); state.last = performance.now(); }};
  // Style alone changes with every animation frame of a carousel or a spinner; it says nothing about the page.
  const observer = new MutationObserver((records) => {{
    if (records.some((r) => r.type !== 'attributes' || r.attributeName !== 'style')) {{
      state.mutated++;
      state.last = performance.now();
    }}
  }});
  observer.observe(document, {{subtree: true, childList: true, attributes: true, characterData: true}});
  const fetch = window.fetch;
  const watchedFetch = function(...args) {{
    state.pending++;
    const answer = fetch.apply(this, args);
    answer.then(settled, settled);
    return answer;
  }};
  if (fetch) window.fetch = watchedFetch;
  const prototype = window.XMLHttpRequest && XMLHttpRequest.prototype;
  const send = prototype && prototype.send;
  const watchedSend = function(...args) {{
    state.pending++;
    this.addEventListener('loadend', settled, {{once: true}});
    return send.apply(this, args);
  }};
  if (send) prototype.send = watchedSend;
  state.stop = () => {{
    window.removeEventListener('mouseup', released, true);
    window.removeEventListener('click', follow);
    observer.disconnect();
    if (window.fetch === watchedFetch) window.fetch = fetch;
    if (send && prototype.send === watchedSend) prototype.send = send;
    delete window[{key}];
  }};
  window[{key}] = state;
  return 0;
}})()"
    )
}

/// `{quiet, pending, mutated, done}`: checks whether the page watched by `quiet_watch_script` has settled and,
/// when settled (`pending === 0` and either `quiet >= quiet_ms` or `mutated === 0 && quiet >= idle_ms`), stops the
/// watcher in the same round-trip.
#[uniffi::export(name = "core_agent_quiet_settle_script")]
pub fn quiet_settle_script(key: String, quiet_ms: u32, idle_ms: u32) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  const state = window[{key}];
  if (!state) return null;
  // Both shells also test quiet themselves. Their usual deadline still bounds a lost release.
  const quiet = state.releases ? 0 : performance.now() - state.last;
  const done = state.pending === 0 && (quiet >= {quiet_ms} || (state.mutated === 0 && quiet >= {idle_ms}));
  const answer = {{done, quiet, pending: state.pending, mutated: state.mutated, link: state.link || null}};
  if (done) state.stop();
  return answer;
}})()"
    )
}

/// Event-driven wait inside the page using `MutationObserver`: resolves `true` immediately when `selector` or
/// `text` matches, or `false` after `timeout_ms`.
#[uniffi::export(name = "core_agent_wait_script")]
pub fn wait_script(selector: Option<String>, text: Option<String>, timeout_ms: u32) -> String {
    let predicate = if let Some(selector) = selector {
        let lit = super::javascript_literal(selector);
        format!("() => !!document.querySelector({lit})")
    } else if let Some(text) = text {
        let lit = super::javascript_literal(text);
        format!("() => (document.body?.innerText || '').includes({lit})")
    } else {
        "() => document.readyState === 'complete'".to_owned()
    };
    format!(
        r"new Promise((resolve) => {{
  const check = {predicate};
  if (check()) {{ resolve(true); return; }}
  let settled = false;
  const finish = (ok) => {{
    if (settled) return;
    settled = true;
    observer.disconnect();
    clearTimeout(timer);
    clearInterval(fallback);
    resolve(ok);
  }};
  const observer = new MutationObserver(() => {{ if (check()) finish(true); }});
  observer.observe(document.documentElement || document, {{subtree: true, childList: true, attributes: true, characterData: true}});
  const fallback = setInterval(() => {{ if (check()) finish(true); }}, 250);
  const timer = setTimeout(() => finish(check()), {timeout_ms});
}})"
    )
}

/// Auto-diff on a repeat snapshot of the same page/scope/filter: returns a compact diff when it saves substantial
/// text over the budgeted full outline, else `None`.
#[uniffi::export(name = "core_agent_auto_diff")]
pub fn auto_diff(previous: String, current: String, limit: u32) -> Option<String> {
    if current.lines().count() < 4 {
        return None;
    }
    let diff = super::diff(previous, current.clone());
    if diff == "(no changes)" {
        return Some("(no changes since last snapshot; pass --full for the whole page)".to_owned());
    }
    let full_budgeted = budget(current, limit);
    let diff_budgeted = budget(diff, limit);
    if diff_budgeted.len() * 100 < full_budgeted.len() * 65 {
        Some(format!("(changes since last snapshot; pass --full for the whole page)\n{diff_budgeted}"))
    } else {
        None
    }
}

/// URL patterns blocked by CDP `Network.setBlockedURLs` in `--lean` mode (images, fonts, audio, video).
#[uniffi::export(name = "core_agent_lean_blocked_urls")]
pub fn lean_blocked_urls() -> Vec<String> {
    [
        "*.png",
        "*.png?*",
        "*.jpg",
        "*.jpg?*",
        "*.jpeg",
        "*.jpeg?*",
        "*.gif",
        "*.gif?*",
        "*.webp",
        "*.webp?*",
        "*.avif",
        "*.avif?*",
        "*.bmp",
        "*.ico",
        "*.svg",
        "*.svg?*",
        "*.woff",
        "*.woff?*",
        "*.woff2",
        "*.woff2?*",
        "*.ttf",
        "*.otf",
        "*.eot",
        "*.mp4",
        "*.mp4?*",
        "*.webm",
        "*.webm?*",
        "*.m4v",
        "*.mov",
        "*.mp3",
        "*.wav",
        "*.ogg",
        "*.m4a",
        "*.flac",
        "*.aac",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

/// `{quiet, pending}`: how long the page watched by `quiet_watch_script` has had no DOM change or finished request,
/// in ms, and how many requests are still out; `null` once the page has gone. With `stop`, it stops watching.
#[uniffi::export(name = "core_agent_quiet_poll_script")]
pub fn quiet_poll_script(key: String, stop: bool) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  const state = window[{key}];
  if (!state) return null;
  const answer = {{quiet: performance.now() - state.last, pending: state.pending, link: state.link || null}};
  if ({stop}) state.stop();
  return answer;
}})()"
    )
}

/// Answers the page's `alert`, `confirm` and `prompt` itself while an agent acts, under `window[key]`, so the page
/// never stops on a dialog nobody sees: an alert is accepted, a confirm or prompt gets the answer the agent armed
/// with `openarc dialog`, else is dismissed. A `print()` waits for the action to answer: Chromium's print preview
/// holds the page until it closes, so the action would never hear back. Each dialog is logged for the action's
/// report. `restore()` puts the page's own functions back.
#[uniffi::export(name = "core_agent_dialog_shim_script")]
pub fn dialog_shim_script(key: String) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  if (window[{key}]) return 0;
  const state = {{log: [], armed: null}};
  const own = {{alert: window.alert, confirm: window.confirm, prompt: window.prompt, print: window.print}};
  const text = (value) => String(value ?? '').slice(0, 300);
  window.alert = function(message) {{ state.log.push({{kind: 'alert', message: text(message), answer: 'accepted'}}); }};
  window.confirm = function(message) {{
    const armed = state.armed; state.armed = null;
    const accepted = !!(armed && armed.accept);
    state.log.push({{kind: 'confirm', message: text(message), answer: accepted ? 'accepted' : 'dismissed', armed: !!armed}});
    return accepted;
  }};
  window.prompt = function(message, value) {{
    const armed = state.armed; state.armed = null;
    const answer = armed && armed.accept ? (armed.text ?? String(value ?? '')) : null;
    state.log.push({{kind: 'prompt', message: text(message), answer: answer === null ? 'dismissed' : 'accepted', armed: !!armed}});
    return answer;
  }};
  window.print = function() {{
    if (!state.printing) state.log.push({{kind: 'print', message: '', answer: 'opened'}});
    state.printing = true;
  }};
  state.own = own;
  state.restore = () => {{ Object.assign(window, own); delete window[{key}]; }};
  window[{key}] = state;
  return 0;
}})()"
    )
}

/// The dialogs the shim answered since the last call, as `[{kind, message, answer, armed}]`, emptied; `[]` when
/// the shim isn't in the page. With `restore`, it also takes the shim out and opens the print dialog the page
/// asked for, once this script has answered; without, as in an agent's own tab, the print is dropped, as its
/// preview would hold the page from the agent's next action.
#[uniffi::export(name = "core_agent_dialog_take_script")]
pub fn dialog_take_script(key: String, restore: bool) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  const state = window[{key}];
  if (!state) return [];
  const log = state.log.splice(0);
  if (state.printing) {{
    state.printing = false;
    for (const entry of log) if (entry.kind === 'print') entry.answer = {restore} ? 'opened' : 'skipped';
    if ({restore}) setTimeout(() => state.own.print.call(window), 0);
  }}
  if ({restore}) state.restore();
  return log;
}})()"
    )
}

/// Arms the answer to the page's next `confirm` or `prompt`: accept, with `text` for a prompt, or dismiss.
#[uniffi::export(name = "core_agent_dialog_arm_script")]
pub fn dialog_arm_script(key: String, accept: bool, text: Option<String>) -> String {
    let key = super::javascript_literal(key);
    let text = text.map_or_else(|| "null".to_owned(), super::javascript_literal);
    format!(
        r"(() => {{
  const state = window[{key}];
  if (!state) return false;
  state.armed = {{accept: {accept}, text: {text}}};
  return true;
}})()"
    )
}

/// One line per dialog the page showed while an action ran, saying how it was answered and how to answer it
/// otherwise.
#[uniffi::export(name = "core_agent_dialog_report")]
pub fn dialog_report(dialogs_json: String) -> String {
    let Ok(serde_json::Value::Array(dialogs)) = serde_json::from_str(&dialogs_json) else { return String::new() };
    dialogs
        .iter()
        .map(|dialog| {
            let kind = dialog["kind"].as_str().unwrap_or("dialog");
            let message = dialog["message"].as_str().unwrap_or("");
            let answer = dialog["answer"].as_str().unwrap_or("dismissed");
            if kind == "print" {
                return if answer == "opened" {
                    "dialog: the page opened its print dialog; the page answers again once it closes".to_owned()
                } else {
                    "dialog: the page asked to print; an agent's own tab doesn't open the print dialog".to_owned()
                };
            }
            let hint = if kind != "alert" && answer == "dismissed" && dialog["armed"] != serde_json::Value::Bool(true) {
                "; to accept it, run `openarc dialog accept` and act again"
            } else {
                ""
            };
            format!("dialog: {kind} \"{message}\" was {answer}{hint}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Called on an upload's target: finds the file field it stands for (itself, one inside it, or the one its label
/// names) and keeps it as `window[key].input`. Answers whether it found one.
#[uniffi::export(name = "core_agent_file_field_function")]
pub fn file_field_function(key: String) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"function() {{
  const isField = (e) => e instanceof HTMLInputElement && e.type === 'file';
  const field = isField(this) ? this : this.querySelector?.('input[type=file]')
    || (this instanceof HTMLLabelElement && isField(this.control) ? this.control : null)
    || (isField(this.closest?.('label')?.control) ? this.closest('label').control : null);
  window[{key}] = {{input: field || null}};
  return !!field;
}}"
    )
}

/// Catches the file field a button or a drop zone opens when it is clicked, instead of letting the page open the
/// file picker: `HTMLInputElement`'s `click` and `showPicker` on a file field keep it as `window[key].input`.
/// `window[key].restore()` puts them back.
#[uniffi::export(name = "core_agent_file_chooser_watch_script")]
pub fn file_chooser_watch_script(key: String) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  const prototype = HTMLInputElement.prototype;
  const own = {{click: prototype.click, showPicker: prototype.showPicker}};
  const state = {{input: null}};
  const catching = (name) => function(...args) {{
    if (this.type === 'file') {{ state.input = this; return; }}
    return own[name]?.apply(this, args);
  }};
  prototype.click = catching('click');
  if (own.showPicker) prototype.showPicker = catching('showPicker');
  state.restore = () => {{ prototype.click = own.click; if (own.showPicker) prototype.showPicker = own.showPicker; }};
  window[{key}] = state;
  return 0;
}})()"
    )
}

/// Puts files into the field `window[key].input` from their names, types and base64 bytes, as a person's pick
/// does: `input`, then `change`. For an engine without DevTools' `DOM.setFileInputFiles`.
#[uniffi::export(name = "core_agent_file_fill_script")]
pub fn file_fill_script(key: String, files_json: String) -> String {
    let key = super::javascript_literal(key);
    format!(
        r"(() => {{
  const input = window[{key}]?.input;
  if (!input) return false;
  const transfer = new DataTransfer();
  for (const file of {files_json}) {{
    const bytes = Uint8Array.from(atob(file.data), (c) => c.charCodeAt(0));
    transfer.items.add(new File([bytes], file.name, {{type: file.type}}));
  }}
  input.files = transfer.files;
  input.dispatchEvent(new Event('input', {{bubbles: true}}));
  input.dispatchEvent(new Event('change', {{bubbles: true}}));
  return true;
}})()"
    )
}

/// Called on an element with the point a click will land on, in its frame's viewport: `null` when the click would
/// reach it, else `{disabled: true}` or `{covered: "dialog \"Cookies\""}` naming what is on top.
#[uniffi::export(name = "core_agent_click_check_function")]
pub fn click_check_function() -> String {
    r#"function(x, y, quietKey, count) {
  if (this.disabled || this.getAttribute('aria-disabled') === 'true') return {disabled: true};
  // A frame's elements sit at other coordinates than the page's; the engine aims at those itself.
  if (window.parent !== window) return null;
  const root = this.getRootNode();
  const hit = (root.elementFromPoint ? root : document).elementFromPoint(x, y);
  if (!hit || hit === this || this.contains(hit) || hit.contains(this) ||
      (this.labels && [...this.labels].some((label) => label === hit || label.contains(hit)))) {
    if (count) window[quietKey]?.expectReleases(count);
    return null;
  }
  const blocker = hit.closest('dialog, [role=dialog], [role=alertdialog], [aria-modal=true]') || hit;
  const role = blocker.getAttribute('role') || (blocker.tagName === 'DIALOG' ? 'dialog' : blocker.tagName.toLowerCase());
  const name = (blocker.getAttribute('aria-label') || blocker.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 60);
  const buttons = [...blocker.querySelectorAll('button,[role=button]')].filter(b => b.offsetWidth || b.offsetHeight)
    .slice(0, 8).map(b => (b.getAttribute('aria-label') || b.innerText || '').trim().slice(0, 100)).filter(Boolean);
  return {covered: name ? role + ' "' + name + '"' : role, buttons};
}"#
    .to_owned()
}

/// Find and form preserve the page's refs and run before the snapshot budget is applied.
#[uniffi::export(name = "core_agent_filtered_outline")]
pub fn filtered_outline(outline: String, query: Option<String>, form: bool) -> String {
    let query = query.unwrap_or_default().to_lowercase();
    outline
        .lines()
        .filter(|text| {
            let field = !form
                || matches!(
                    Line::read(text).role,
                    "textbox"
                        | "searchbox"
                        | "combobox"
                        | "listbox"
                        | "checkbox"
                        | "switch"
                        | "radio"
                        | "slider"
                        | "spinbutton"
                        | "option"
                        | "button"
                        | "Date"
                        | "DateTime"
                        | "InputTime"
                );
            field && (query.is_empty() || text.to_lowercase().contains(&query))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Show only unambiguous buttons on the cover. A ref belongs to this exact outline.
#[uniffi::export(name = "core_agent_cover_buttons")]
pub fn cover_buttons(outline: String, buttons: Vec<String>) -> String {
    let refs = ref_labels(outline);
    let mut result = String::new();
    for button in buttons {
        let mut found = refs.iter().filter(|r| r.role == "button" && r.name == button);
        if let Some(label) = found.next()
            && found.next().is_none()
        {
            result.push_str(&format!("\n- button {:?} [ref={}]", label.name, label.reference));
        }
    }
    result
}

/// What a snapshot showed for a ref, to tell later whether the element it names is still the same control.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentRefLabel {
    pub reference: String,
    pub role: String,
    pub name: String,
}

/// Every ref in an outline with the role and name it showed.
#[uniffi::export(name = "core_agent_ref_labels")]
pub fn ref_labels(outline: String) -> Vec<CoreAgentRefLabel> {
    outline
        .split('\n')
        .map(Line::read)
        .filter_map(|line| {
            Some(CoreAgentRefLabel {
                reference: line.reference?.to_owned(),
                role: line.role.to_owned(),
                name: line.name.unwrap_or("").to_owned(),
            })
        })
        .collect()
}

/// Whether the element a ref names has become another control since the snapshot: its role changed, or its name
/// changed beyond one containing the other ("Follow" to "Following" stays the same button).
#[uniffi::export(name = "core_agent_ref_drifted")]
pub fn ref_drifted(role_was: String, name_was: String, role_now: String, name_now: String) -> bool {
    let (was, now) = (name_was.trim().to_lowercase(), name_now.trim().to_lowercase());
    role_was != role_now
        || !(was == now || was.is_empty() || now.is_empty() || was.contains(&now) || now.contains(&was))
}

/// The characters `read` prints by default; `--full` lifts it to `MAXIMUM_LENGTH`.
pub const READ_BUDGET: usize = 40_000;

/// A page's text as an agent reads it: the main content, headings marked with `#`, list items with `-`, a table
/// row per line, each menu as one line naming how many links it hides, links as `[text](url)` with `with_links`,
/// and a `scope:` line when the page says what part of a longer list it shows.
#[uniffi::export(name = "core_agent_read_script")]
pub fn read_script(with_links: bool, maximum: u32) -> String {
    format!("{}({with_links}, {maximum})", include_str!("../agent_page_read.js").trim_end())
}

#[uniffi::export(name = "core_agent_read_budget")]
pub fn read_budget() -> u32 {
    READ_BUDGET as u32
}

#[uniffi::export(name = "core_agent_snapshot_budget")]
pub fn snapshot_budget() -> u32 {
    SNAPSHOT_BUDGET as u32
}

#[uniffi::export(name = "core_agent_page_change_budget")]
pub fn page_change_budget() -> u32 {
    PAGE_CHANGE_BUDGET as u32
}

#[uniffi::export(name = "core_agent_changes_budget")]
pub fn changes_budget() -> u32 {
    CHANGES_BUDGET as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_outlines_stay_whole() {
        let text = "- heading \"Hi\"\n  - link \"Home\" [ref=e1]".to_owned();
        assert_eq!(budget(text.clone(), 1000), text);
    }

    #[test]
    fn disabled_runs_fold() {
        let text = [
            "- list",
            "  - button \"1A\" [ref=e1] [disabled]",
            "  - button \"1B\" [ref=e2] [disabled]",
            "  - button \"1C\" [ref=e3] [disabled]",
            "  - button \"1D\" [ref=e4]",
        ]
        .join("\n");
        assert_eq!(budget(text, 1000), "- list\n  - 3 disabled buttons (\"1A\" … \"1C\")\n  - button \"1D\" [ref=e4]");
    }

    #[test]
    fn a_disabled_run_with_children_stays() {
        let text = [
            "- button \"1A\" [ref=e1] [disabled]",
            "- button \"1B\" [ref=e2] [disabled]",
            "- button \"1C\" [ref=e3] [disabled]",
            "  - StaticText \"inside\"",
        ]
        .join("\n");
        assert_eq!(budget(text.clone(), 1000), text);
    }

    #[test]
    fn cutting_keeps_controls_first() {
        let mut lines = vec!["- heading \"Results\"".to_owned()];
        for index in 0..50 {
            lines.push(format!("  - StaticText \"a long line of text number {index} that says little\""));
            lines.push(format!("  - link \"Result {index}\" [ref=e{index}]"));
        }
        let cut = budget(lines.join("\n"), 1200);
        assert!(characters(&cut).len() < 1400);
        assert!(cut.contains("link \"Result 0\""));
        assert!(cut.contains("heading \"Results\""));
        assert!(!cut.contains("StaticText"));
        assert!(cut.ends_with("pass --full."));
        let links = cut.lines().filter(|line| line.contains("[ref=")).count();
        assert!(links > 20, "{links} links kept");
    }

    #[test]
    fn changes_list_added_changed_and_removed() {
        let before = [
            "- textbox \"Date\" [ref=e1] value=\"2026-11-06\"",
            "- button \"Save\" [ref=e2]",
            "- link \"Old\" [ref=e3]",
        ]
        .join("\n");
        let after = [
            "- heading \"Saved\"",
            "- textbox \"Date\" [ref=e1] value=\"2026-11-09\"",
            "- button \"Save\" [ref=e2]",
            "- textbox \"Title\" [ref=e4] [required]",
        ]
        .join("\n");
        assert_eq!(
            changes(before, after, 4000),
            "~ textbox \"Date\" [ref=e1] value=\"2026-11-09\" (was value=\"2026-11-06\")\n\
             + textbox \"Title\" [ref=e4] [required]\n\
             - link \"Old\" [ref=e3]"
        );
    }

    #[test]
    fn many_added_options_fold() {
        let before = "- combobox \"Start\" [ref=e1]".to_owned();
        let mut after = vec!["- combobox \"Start\" [ref=e1] [expanded]".to_owned()];
        for index in 2..=49 {
            after.push(format!("  - option \"{index}:00\" [ref=e{index}]"));
        }
        assert_eq!(
            changes(before, after.join("\n"), 4000),
            "~ combobox \"Start\" [ref=e1] [expanded]\n+ 48 options (\"2:00\" … \"49:00\"; e2…e49)"
        );
    }

    #[test]
    fn many_removed_are_counted() {
        let before = (1..=11).map(|index| format!("- link \"{index}\" [ref=e{index}]")).collect::<Vec<_>>().join("\n");
        assert_eq!(changes(before, String::new(), 4000), "- 11 removed: e1 e2 e3 e4 e5 e6 e7 e8 …");
    }

    #[test]
    fn nothing_changed() {
        let text = "- link \"A\" [ref=e1]".to_owned();
        assert_eq!(changes(text.clone(), text, 4000), "(no visible changes)");
    }

    #[test]
    fn changes_are_cut_to_the_limit() {
        let after = (1..=40)
            .map(|index| format!("- link \"Link {index}\" [ref=e{index}]\n- button \"B{index}\" [ref=b{index}]"));
        let report = changes(String::new(), after.collect::<Vec<_>>().join("\n"), 200);
        assert!(report.ends_with("`snapshot -i` lists them all."));
        assert!(characters(&report).len() < 300);
    }

    #[test]
    fn lines_read_their_parts() {
        let line = Line::read("    - textbox \"Say \\\"hi\\\"\" [ref=e12] value=\"x\" [disabled]");
        assert_eq!(line.depth, 2);
        assert_eq!(line.role, "textbox");
        assert_eq!(line.reference, Some("e12"));
        assert!(line.disabled);
        let plain = Line::read("- StaticText \"Hello\"");
        assert_eq!(plain.name, Some("Hello"));
        assert_eq!(plain.priority(), 2);
    }
    #[test]
    fn focus_alone_is_no_change() {
        let before =
            "- textbox \"Title\" [ref=e1] value=\"Smoke title\" [focused]\n- button \"Save\" [ref=e2] [disabled]";
        let after = "- textbox \"Title\" [ref=e1] value=\"Smoke title\"\n- button \"Save\" [ref=e2] [focused]";
        assert_eq!(changes(before.into(), after.into(), 4000), "~ button \"Save\" [ref=e2] [focused] (was [disabled])");
    }

    #[test]
    fn attributes_keep_quoted_values_whole() {
        assert_eq!(
            attributes("textbox \"Name\" [ref=e1] value=\"a b [c]\" [required]"),
            ["[ref=e1]", "value=\"a b [c]\"", "[required]"]
        );
    }
    #[test]
    fn narrow_before_budget_and_avoid_ambiguous_cover_buttons() {
        let text = "- link \"Details\" [ref=e9]\n- button \"Next\" [ref=e2]\n- textbox \"Name\" [ref=e3]";
        assert_eq!(filtered_outline(text.into(), Some("NAME".into()), true), "- textbox \"Name\" [ref=e3]");
        assert!(!filtered_outline(text.into(), None, true).contains("Details"));
        assert!(cover_buttons(text.into(), vec!["Next".into()]).contains("ref=e2"));
        assert!(cover_buttons(format!("{text}\n{text}"), vec!["Next".into()]).is_empty());
    }

    #[test]
    fn refs_keep_their_labels() {
        let labels =
            ref_labels("- heading \"Form\"\n  - button \"Save\" [ref=e2] [disabled]\n  - textbox [ref=e3]".into());
        assert_eq!(
            labels,
            [
                CoreAgentRefLabel { reference: "e2".into(), role: "button".into(), name: "Save".into() },
                CoreAgentRefLabel { reference: "e3".into(), role: "textbox".into(), name: String::new() },
            ]
        );
    }

    #[test]
    fn drift_is_another_control() {
        assert!(!ref_drifted("button".into(), "Follow".into(), "button".into(), "Following".into()));
        assert!(ref_drifted("button".into(), "Save".into(), "link".into(), "Save".into()));
        assert!(ref_drifted("button".into(), "Save".into(), "button".into(), "Delete".into()));
        assert!(!ref_drifted("textbox".into(), String::new(), "textbox".into(), "Email".into()));
    }
    #[test]
    fn dialogs_say_how_they_were_answered() {
        let report = dialog_report(
            r#"[{"kind":"alert","message":"Saved","answer":"accepted"},{"kind":"confirm","message":"Delete?","answer":"dismissed","armed":false}]"#.into(),
        );
        assert_eq!(
            report,
            "dialog: alert \"Saved\" was accepted\ndialog: confirm \"Delete?\" was dismissed; to accept it, run \
             `openarc dialog accept` and act again"
        );
        assert_eq!(dialog_report("[]".into()), "");
    }
    #[test]
    fn a_print_waits_for_the_action_to_answer() {
        assert_eq!(
            dialog_report(r#"[{"kind":"print","message":"","answer":"opened"}]"#.into()),
            "dialog: the page opened its print dialog; the page answers again once it closes"
        );
        assert_eq!(
            dialog_report(r#"[{"kind":"print","message":"","answer":"skipped"}]"#.into()),
            "dialog: the page asked to print; an agent's own tab doesn't open the print dialog"
        );
        let shim = dialog_shim_script("k".into());
        assert!(shim.contains("print: window.print") && shim.contains("window.print = function()"));
        assert!(dialog_take_script("k".into(), true).contains("setTimeout(() => state.own.print.call(window), 0)"));
        assert!(dialog_take_script("k".into(), false).contains("if (false) setTimeout"));
    }

    #[test]
    fn long_repeating_lists_fold_when_budgeted() {
        let mut lines = vec!["- button \"Refresh\" [ref=e1]".to_owned()];
        for i in 1..=120 {
            lines.push(format!("- link \"Order #{i}\" [ref=e{}]", i * 2));
            lines.push(format!("- button \"Approve\" [ref=e{}]", i * 2 + 1));
        }
        let raw = lines.join("\n");
        let budgeted = budget(raw.clone(), SNAPSHOT_BUDGET as u32);
        assert!(budgeted.lines().count() < 60, "expected folded list, got {} lines", budgeted.lines().count());
        assert!(budgeted.contains("more items"), "{budgeted}");
        assert!(budgeted.contains("Order #1\""), "{budgeted}");
        assert!(budgeted.contains("Order #120\""), "{budgeted}");
        // `--full` lifts folding so every line stays.
        let full = budget(raw, super::super::MAXIMUM_LENGTH as u32);
        assert_eq!(full.lines().count(), 241);
    }

    #[test]
    fn auto_diff_shrinks_repeat_scans() {
        let mut before = vec!["- heading \"Orders\"".to_owned(), "- button \"Refresh\" [ref=e1]".to_owned()];
        for i in 1..=20 {
            before.push(format!("- link \"Item {i}\" [ref=e{}]", i + 1));
        }
        let mut after = before.clone();
        after[1] = "- button \"Refreshed\" [ref=e1]".to_owned();
        let before_text = before.join("\n");
        let after_text = after.join("\n");
        let compact = auto_diff(before_text.clone(), after_text.clone(), SNAPSHOT_BUDGET as u32).unwrap();
        assert!(compact.len() < after_text.len() / 2, "{compact}");
        assert!(compact.contains("Refreshed"), "{compact}");
        let unchanged = auto_diff(after_text.clone(), after_text, SNAPSHOT_BUDGET as u32).unwrap();
        assert!(unchanged.contains("no changes"), "{unchanged}");
    }
}

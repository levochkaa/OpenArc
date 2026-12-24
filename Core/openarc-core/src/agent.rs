//! What the agent protocol (`openarc` and the MCP server) reads of a page: an outline of the accessibility tree
//! with a ref on everything it can act on, what changed since the last outline, keys by name, and the scripts that
//! act on a page without a debugger. The platform runs the requests against its windows and engines.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::import::foundation::{
    Object, array, boolean, characters, int, lowercased, object, parse_json, string, uppercased,
};
use crate::sync::text::{same, trim};

/// Match by field metadata. The client needs only DOM IDs, never the contents of the controls.
#[uniffi::export(name = "core_agent_sensitive_selector")]
pub fn sensitive_selector() -> String {
    "input:is([type=password i],[autocomplete~=current-password i],[autocomplete~=new-password i],[autocomplete~=one-time-code i],[autocomplete~=cc-number i],[autocomplete~=cc-csc i],[name*=password i],[name=otp i],[name=cvv i],[name=cvc i])".to_owned()
}

/// The longest outline, in characters; the rest is left out with a note.
pub const MAXIMUM_LENGTH: usize = 120_000;

const INTERACTIVE_ROLES: [&str; 20] = [
    "Date",
    "DateTime",
    "InputTime",
    "button",
    "checkbox",
    "combobox",
    "link",
    "listbox",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];
const SILENT_ROLES: [&str; 12] = [
    "none",
    "generic",
    "InlineTextBox",
    "LineBreak",
    "StaticText",
    "RootWebArea",
    "paragraph",
    "group",
    "presentation",
    "LabelText",
    "ListMarker",
    "Section",
];
const REPORTED_STATES: [&str; 6] = ["checked", "selected", "expanded", "disabled", "focused", "required"];

// MARK: - Trees

/// A DevTools `Accessibility.getFullAXTree` answer.
#[derive(uniffi::Object)]
pub struct CoreAgentTree {
    json: Object,
}

/// A tree from a DevTools answer; `None` when the answer is not a JSON object.
#[uniffi::export(name = "core_agent_tree")]
pub fn agent_tree(json: String) -> Option<Arc<CoreAgentTree>> {
    match parse_json(json.as_bytes())? {
        Value::Object(json) => Some(Arc::new(CoreAgentTree { json })),
        _ => None,
    }
}

#[uniffi::export]
impl CoreAgentTree {
    /// The tree's nodes, of any kind.
    pub fn node_count(&self) -> u64 {
        array(self.json.get("nodes")).map_or(0, Vec::len) as u64
    }

    pub fn has_text_field(&self) -> bool {
        nodes(&self.json).into_iter().any(|n| matches!(role(n), "textbox" | "searchbox" | "spinbutton"))
    }

    /// The DOM nodes of the tree's frame elements, in tree order.
    pub fn frame_elements(&self) -> Vec<i64> {
        nodes(&self.json)
            .into_iter()
            .filter(|node| role(node) == "Iframe")
            .filter_map(|node| int(node.get("backendDOMNodeId")))
            .collect()
    }
}

/// A child frame's tree, under the DOM node of its frame element.
#[derive(uniffi::Record)]
pub struct CoreAgentFrame {
    pub element: i64,
    pub tree: Arc<CoreAgentTree>,
}

/// A ref an outline gave a DOM node; refs last as long as the page they came from.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentRef {
    pub node: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentOutline {
    pub text: String,
    /// The page's refs, the earlier ones and any the outline added.
    pub refs: Vec<CoreAgentRef>,
}

/// `tree["nodes"] as? [[String: Any]] ?? []`.
fn nodes(tree: &Object) -> Vec<&Object> {
    array(tree.get("nodes")).and_then(|nodes| nodes.iter().map(Value::as_object).collect()).unwrap_or_default()
}

fn role(node: &Object) -> &str {
    string(object(node.get("role")).and_then(|role| role.get("value"))).unwrap_or("")
}

/// `value as? [String]`.
fn strings(value: Option<&Value>) -> Option<Vec<&str>> {
    array(value)?.iter().map(Value::as_str).collect()
}

/// C's `%.16g`, as `NSNumber` describes a double.
fn general_16(value: f64) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".to_owned() } else { "0".to_owned() };
    }
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".to_owned()
        } else if value < 0.0 {
            "-inf".to_owned()
        } else {
            "inf".to_owned()
        };
    }
    let scientific = format!("{value:.15e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let strip = |text: &str| -> String {
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() }
    };
    if !(-4..16).contains(&exponent) {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{}e{sign}{:02}", strip(mantissa), exponent.abs());
    }
    let decimals = usize::try_from(15 - exponent).unwrap_or(0);
    strip(&format!("{value:.decimals$}"))
}

/// `"\(value)"` of a value `JSONSerialization` read.
fn description(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => if *flag { "1" } else { "0" }.to_owned(),
        Value::Null => "<null>".to_owned(),
        Value::Number(number) => match (number.as_i64(), number.as_u64()) {
            (Some(whole), _) => whole.to_string(),
            (None, Some(whole)) => whole.to_string(),
            _ => general_16(number.as_f64().unwrap_or(0.0)),
        },
        // Accessibility values are strings, numbers and Booleans; Foundation describes collections its own way.
        other => other.to_string(),
    }
}

fn prefix(text: &str, count: usize) -> String {
    characters(text).into_iter().take(count).collect()
}

/// `Int(text)`: an optional sign, then ASCII digits that fit.
fn parse_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A node as the outline reads it.
struct Node {
    ignored: bool,
    role: String,
    name: String,
    backend: Option<i64>,
    value: Option<String>,
    states: Vec<(String, Option<bool>, String)>,
    children: Vec<String>,
}

impl Node {
    fn read(node: &Object, prefix: &str) -> Self {
        let properties: Vec<&Object> = array(node.get("properties"))
            .and_then(|properties| properties.iter().map(Value::as_object).collect())
            .unwrap_or_default();
        let states = properties
            .into_iter()
            .filter_map(|property| {
                let key = string(property.get("name")).filter(|key| REPORTED_STATES.contains(key))?;
                let value = object(property.get("value")).and_then(|value| value.get("value"))?;
                Some((key.to_owned(), boolean(Some(value)), description(value)))
            })
            .collect();
        Self {
            ignored: boolean(node.get("ignored")).unwrap_or(false),
            role: role(node).to_owned(),
            name: trim(string(object(node.get("name")).and_then(|name| name.get("value"))).unwrap_or("")).to_owned(),
            backend: int(node.get("backendDOMNodeId")),
            value: object(node.get("value")).and_then(|value| value.get("value")).map(description),
            states,
            children: strings(node.get("childIds"))
                .unwrap_or_default()
                .into_iter()
                .map(|child| format!("{prefix}{child}"))
                .collect(),
        }
    }
}

#[derive(Default)]
struct Index {
    by_id: HashMap<String, Node>,
    frame_roots: HashMap<i64, String>,
}

impl Index {
    /// Adds a tree's nodes under `prefix`, as frames number their nodes from 1 too, and returns its root's ID.
    fn add(&mut self, tree: &Object, prefix: &str) -> Option<String> {
        let nodes = nodes(tree);
        for node in &nodes {
            if let Some(id) = string(node.get("nodeId")) {
                self.by_id.insert(format!("{prefix}{id}"), Node::read(node, prefix));
            }
        }
        let root = nodes.iter().find(|node| !node.contains_key("parentId")).or(nodes.first())?;
        let id = format!("{prefix}{}", string(root.get("nodeId"))?);
        self.by_id.contains_key(&id).then_some(id)
    }
}

struct Outliner<'a> {
    index: &'a Index,
    interactive_only: bool,
    refs: &'a mut HashMap<i64, String>,
    next_ref: i64,
    lines: Vec<String>,
    length: usize,
    path: Vec<&'a str>,
    masked: Option<std::collections::HashSet<i64>>,
}

impl<'a> Outliner<'a> {
    fn visit(&mut self, id: &'a str, depth: usize) {
        if self.length >= MAXIMUM_LENGTH || self.path.contains(&id) {
            return;
        }
        let Some(node) = self.index.by_id.get(id) else { return };
        // A text field's value can also appear in StaticText under its shadow root.
        // If the DOM lookup failed, keep field labels and refs but omit their contents.
        let masked = match &self.masked {
            Some(ids) => node.backend.is_some_and(|id| ids.contains(&id)),
            None => matches!(node.role.as_str(), "textbox" | "searchbox" | "spinbutton"),
        };
        let mut child_depth = depth;
        let is_interactive = INTERACTIVE_ROLES.contains(&node.role.as_str());
        let is_shown = !node.ignored
            && (is_interactive
                || (!self.interactive_only
                    && (!SILENT_ROLES.contains(&node.role.as_str())
                        || (node.role == "StaticText" && !node.name.is_empty()))));
        if is_shown {
            let mut line = "  ".repeat(depth) + "- " + &node.role;
            if !node.name.is_empty() {
                line += &format!(" \"{}\"", prefix(&node.name, 200));
            }
            if is_interactive && let Some(backend) = node.backend {
                let reference = self.refs.get(&backend).cloned().unwrap_or_else(|| {
                    let reference = format!("e{}", self.next_ref);
                    self.next_ref += 1;
                    reference
                });
                line += &format!(" [ref={reference}]");
                self.refs.insert(backend, reference);
            }
            if !masked
                && let Some(value) = node.value.as_deref().filter(|value| !value.is_empty() && !same(&node.name, value))
            {
                line += &format!(" value=\"{}\"", prefix(value, 200));
            }
            for (key, flag, text) in &node.states {
                match flag {
                    Some(true) => line += &format!(" [{key}]"),
                    None if text != "false" => line += &format!(" [{key}={text}]"),
                    _ => {}
                }
            }
            self.length += characters(&line).len() + 1;
            self.lines.push(line);
            child_depth += 1;
        }
        // Chromium also exposes individual segments and a picker from the UA
        // shadow tree. Only the containing input accepts an ISO value.
        if masked
            || is_shown && node.backend.is_some() && matches!(node.role.as_str(), "Date" | "DateTime" | "InputTime")
        {
            return;
        }
        self.path.push(id);
        for child in &node.children {
            if self.index.by_id.contains_key(child) {
                self.visit(child, child_depth);
            }
        }
        if node.role == "Iframe"
            && let Some(frame_root) = node.backend.and_then(|element| self.index.frame_roots.get(&element))
        {
            if !is_shown && !self.interactive_only {
                self.lines.push("  ".repeat(depth) + "- Iframe");
                child_depth += 1;
            }
            self.visit(frame_root, if self.interactive_only { depth } else { child_depth });
        }
        self.path.pop();
    }
}

/// The outline of the element with DOM node `scope`, or the whole page; `None` when that element has no
/// accessibility node. Each child frame's tree shows under its frame.
#[uniffi::export(name = "core_agent_outline")]
pub fn outline(
    tree: Arc<CoreAgentTree>,
    frames: Vec<CoreAgentFrame>,
    interactive_only: bool,
    refs: Vec<CoreAgentRef>,
    scope: Option<i64>,
    masked_nodes: Option<Vec<i64>>,
) -> Option<CoreAgentOutline> {
    let mut known: HashMap<i64, String> = refs.into_iter().map(|reference| (reference.node, reference.name)).collect();
    let next_ref =
        known.values().filter_map(|name| parse_int(&characters(name).get(1..)?.concat())).max().unwrap_or(0) + 1;
    let mut index = Index::default();
    let Some(page_root) = index.add(&tree.json, "") else {
        return Some(CoreAgentOutline { text: String::new(), refs: sorted(known) });
    };
    let mut frames: Vec<&CoreAgentFrame> = frames.iter().collect();
    frames.sort_by_key(|frame| frame.element);
    for (number, frame) in frames.iter().enumerate() {
        if let Some(root) = index.add(&frame.tree.json, &format!("f{}:", number + 1)) {
            index.frame_roots.insert(frame.element, root);
        }
    }
    let root = match scope {
        None => page_root,
        Some(scope) => index.by_id.iter().find(|(_, node)| node.backend == Some(scope)).map(|(id, _)| id.clone())?,
    };
    let mut outliner = Outliner {
        index: &index,
        interactive_only,
        refs: &mut known,
        next_ref,
        lines: Vec::new(),
        length: 0,
        path: Vec::new(),
        masked: masked_nodes.map(|ids| ids.into_iter().collect()),
    };
    outliner.visit(&root, 0);
    if outliner.length >= MAXIMUM_LENGTH {
        outliner
            .lines
            .push("… the page is longer than this snapshot; read one part with a selector or a ref.".to_owned());
    }
    let text = outliner.lines.join("\n");
    Some(CoreAgentOutline { text, refs: sorted(known) })
}

fn sorted(refs: HashMap<i64, String>) -> Vec<CoreAgentRef> {
    let mut refs: Vec<CoreAgentRef> = refs.into_iter().map(|(node, name)| CoreAgentRef { node, name }).collect();
    refs.sort_by_key(|reference| reference.node);
    refs
}

// MARK: - Changes

#[derive(Clone, Copy)]
enum Change {
    Insert(usize),
    Remove(usize),
}

/// A region of the edit graph: `left..right` of the old lines, `top..bottom` of the new ones.
#[derive(Clone, Copy)]
struct Rect {
    left: isize,
    top: isize,
    right: isize,
    bottom: isize,
}

impl Rect {
    fn width(self) -> isize {
        self.right - self.left
    }

    fn size(self) -> isize {
        self.width() + self.bottom - self.top
    }

    fn delta(self) -> isize {
        self.width() - (self.bottom - self.top)
    }

    fn is_odd(self) -> bool {
        self.delta() % 2 != 0
    }

    /// Follows equal lines in from both corners.
    fn shrunk(mut self, old: &[&str], new: &[&str]) -> Self {
        while self.left < self.right && self.top < self.bottom && same(old[self.left as usize], new[self.top as usize])
        {
            self.left += 1;
            self.top += 1;
        }
        while self.right > self.left
            && self.bottom > self.top
            && same(old[self.right as usize - 1], new[self.bottom as usize - 1])
        {
            self.right -= 1;
            self.bottom -= 1;
        }
        self
    }
}

/// Swift's `difference(from:)`: the standard library's linear-space Myers search for middle snakes, whose
/// choices between equally short edits this repeats.
struct Myers<'a> {
    old: &'a [&'a str],
    new: &'a [&'a str],
    buffer: Vec<isize>,
    forward_offset: isize,
    backward_offset: isize,
}

impl Myers<'_> {
    fn forward(&self, index: isize) -> isize {
        self.buffer[(self.forward_offset + index) as usize]
    }

    fn backward(&self, index: isize) -> isize {
        self.buffer[(self.backward_offset + index) as usize]
    }

    fn set_forward(&mut self, index: isize, value: isize) {
        self.buffer[(self.forward_offset + index) as usize] = value;
    }

    fn set_backward(&mut self, index: isize, value: isize) {
        self.buffer[(self.backward_offset + index) as usize] = value;
    }

    fn changes(&mut self, initial: Rect) -> Vec<Change> {
        let mut result = Vec::new();
        let mut stack = Vec::new();
        let mut current = initial;
        loop {
            let (edit, snake) = self.middle_snake(current);
            result.extend(edit);
            let Some(snake) = snake else {
                match stack.pop() {
                    Some(next) => current = next,
                    None => return result,
                }
                continue;
            };
            let head = Rect { left: current.left, top: current.top, right: snake.left, bottom: snake.top };
            let tail = Rect { left: snake.right, top: snake.bottom, right: current.right, bottom: current.bottom };
            current = head.shrunk(self.old, self.new);
            stack.push(tail.shrunk(self.old, self.new));
        }
    }

    fn middle_snake(&mut self, rect: Rect) -> (Option<Change>, Option<Rect>) {
        if rect.size() <= 1 {
            return match rect.size() {
                0 => (None, None),
                _ if rect.width() == 1 => (Some(Change::Remove(rect.left as usize)), None),
                _ => (Some(Change::Insert(rect.top as usize)), None),
            };
        }
        self.set_forward(1, rect.left);
        self.set_backward(1, rect.bottom);
        for depth in 0..=(rect.size() + 1) / 2 {
            if rect.is_odd() {
                if let Some(found) = self.forward_search(rect, depth) {
                    return (Some(found.0), Some(found.1));
                }
                self.backward_search(rect, depth);
            } else {
                self.forward_search(rect, depth);
                if let Some(found) = self.backward_search(rect, depth) {
                    return (Some(found.0), Some(found.1));
                }
            }
        }
        (None, None)
    }

    fn forward_search(&mut self, rect: Rect, depth: isize) -> Option<(Change, Rect)> {
        let mut k = depth;
        while k >= -depth {
            let (mut right, mut bottom, left, is_insertion, edit_index);
            if k == -depth || (k != depth && self.forward(k - 1) < self.forward(k + 1)) {
                right = self.forward(k + 1);
                left = right;
                bottom = rect.top + (right - rect.left) - k;
                is_insertion = true;
                edit_index = bottom - 1;
            } else {
                left = self.forward(k - 1);
                right = left + 1;
                bottom = rect.top + (right - rect.left) - k;
                is_insertion = false;
                edit_index = left;
            }
            let top = if depth == 0 || right != left { bottom } else { bottom - 1 };
            while right < rect.right
                && bottom < rect.bottom
                && same(self.old[right as usize], self.new[bottom as usize])
            {
                right += 1;
                bottom += 1;
            }
            self.set_forward(k, right);
            if rect.is_odd() {
                let c = k - rect.delta();
                if c > -depth && c < depth && bottom >= self.backward(c) {
                    let edit = if is_insertion {
                        Change::Insert(edit_index as usize)
                    } else {
                        Change::Remove(edit_index as usize)
                    };
                    return Some((edit, Rect { left, top, right, bottom }));
                }
            }
            k -= 2;
        }
        None
    }

    fn backward_search(&mut self, rect: Rect, depth: isize) -> Option<(Change, Rect)> {
        let mut c = depth;
        while c >= -depth {
            let k = c + rect.delta();
            let (mut left, mut top, bottom, is_insertion, edit_index);
            if c == -depth || (c != depth && self.backward(c - 1) > self.backward(c + 1)) {
                top = self.backward(c + 1);
                bottom = top;
                left = rect.left + (top - rect.top) + k;
                is_insertion = false;
                edit_index = left;
            } else {
                bottom = self.backward(c - 1);
                top = bottom - 1;
                left = rect.left + (top - rect.top) + k;
                is_insertion = true;
                edit_index = top;
            }
            let right = if depth == 0 || top != bottom { left } else { left + 1 };
            while left > rect.left && top > rect.top && same(self.old[left as usize - 1], self.new[top as usize - 1]) {
                left -= 1;
                top -= 1;
            }
            self.set_backward(c, top);
            if !rect.is_odd() && k >= -depth && k <= depth && left <= self.forward(k) {
                let edit = if is_insertion {
                    Change::Insert(edit_index as usize)
                } else {
                    Change::Remove(edit_index as usize)
                };
                return Some((edit, Rect { left, top, right, bottom }));
            }
            c -= 2;
        }
        None
    }
}

fn difference(old: &[&str], new: &[&str]) -> Vec<Change> {
    let rect = Rect { left: 0, top: 0, right: old.len() as isize, bottom: new.len() as isize }.shrunk(old, new);
    let size = rect.size();
    let range = size * 2 + 1;
    let mut myers =
        Myers { old, new, buffer: vec![0; (range * 2) as usize], forward_offset: size, backward_offset: range + size };
    myers.changes(rect)
}

/// The lines that changed between two outlines: `+` for new ones, `-` for gone ones, each under the nearest
/// unchanged line above it for context.
#[uniffi::export(name = "core_agent_diff")]
pub fn diff(old_text: String, new_text: String) -> String {
    let before: Vec<&str> = old_text.split('\n').collect();
    let after: Vec<&str> = new_text.split('\n').collect();
    let changes = difference(&before, &after);
    if changes.is_empty() {
        return "(no changes)".to_owned();
    }
    let mut removed = vec![false; before.len()];
    let mut inserted = vec![false; after.len()];
    for change in changes {
        match change {
            Change::Remove(offset) => removed[offset] = true,
            Change::Insert(offset) => inserted[offset] = true,
        }
    }
    let mut output: Vec<String> = Vec::new();
    let mut context: Option<&str> = None;
    let (mut old_index, mut new_index) = (0, 0);
    while old_index < before.len() || new_index < after.len() {
        let line = if removed.get(old_index) == Some(&true) {
            old_index += 1;
            format!("- {}", before[old_index - 1])
        } else if inserted.get(new_index) == Some(&true) {
            new_index += 1;
            format!("+ {}", after[new_index - 1])
        } else {
            context = Some(after[new_index]);
            old_index += 1;
            new_index += 1;
            continue;
        };
        if let Some(shown) = context.take() {
            output.push(format!("  {shown}"));
        }
        output.push(line);
    }
    output.join("\n")
}

// MARK: - Keys

/// A key for `Input.dispatchKeyEvent`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentKey {
    pub key: String,
    pub code: String,
    pub virtual_code: i64,
    pub text: Option<String>,
}

/// A key by the names people and agents use: a named key, or one character.
#[uniffi::export(name = "core_agent_key")]
pub fn key(name: String) -> Option<CoreAgentKey> {
    let named = |key: &str, code: &str, virtual_code: i64, text: Option<&str>| CoreAgentKey {
        key: key.to_owned(),
        code: code.to_owned(),
        virtual_code,
        text: text.map(str::to_owned),
    };
    let found = match lowercased(&name).as_str() {
        "enter" | "return" => Some(named("Enter", "Enter", 13, Some("\r"))),
        "tab" => Some(named("Tab", "Tab", 9, None)),
        "escape" | "esc" => Some(named("Escape", "Escape", 27, None)),
        "backspace" => Some(named("Backspace", "Backspace", 8, None)),
        "delete" => Some(named("Delete", "Delete", 46, None)),
        "space" => Some(named(" ", "Space", 32, Some(" "))),
        "arrowup" => Some(named("ArrowUp", "ArrowUp", 38, None)),
        "arrowdown" => Some(named("ArrowDown", "ArrowDown", 40, None)),
        "arrowleft" => Some(named("ArrowLeft", "ArrowLeft", 37, None)),
        "arrowright" => Some(named("ArrowRight", "ArrowRight", 39, None)),
        "home" => Some(named("Home", "Home", 36, None)),
        "end" => Some(named("End", "End", 35, None)),
        "pageup" => Some(named("PageUp", "PageUp", 33, None)),
        "pagedown" => Some(named("PageDown", "PageDown", 34, None)),
        _ => None,
    };
    if found.is_some() {
        return found;
    }
    if characters(&name).len() != 1 {
        return None;
    }
    let upper = uppercased(&name);
    let scalar = upper.chars().next()?;
    Some(CoreAgentKey {
        key: name.clone(),
        code: format!("Key{upper}"),
        virtual_code: i64::from(u32::from(scalar)),
        text: Some(name),
    })
}

// MARK: - Page scripts

/// Text as a JavaScript string literal, as `JSONSerialization` writes a JSON string.
#[uniffi::export(name = "core_agent_javascript_literal")]
pub fn javascript_literal(text: String) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for character in text.chars() {
        match character {
            '"' => literal.push_str("\\\""),
            '\\' => literal.push_str("\\\\"),
            '/' => literal.push_str("\\/"),
            '\u{8}' => literal.push_str("\\b"),
            '\u{C}' => literal.push_str("\\f"),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\t' => literal.push_str("\\t"),
            control if u32::from(control) < 0x20 => literal.push_str(&format!("\\u{:04x}", u32::from(control))),
            other => literal.push(other),
        }
    }
    literal.push('"');
    literal
}

/// A Space color from `#rrggbb`, as red, green and blue from 0 to 1.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreAgentColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

#[uniffi::export(name = "core_agent_color")]
pub fn color(hex: String) -> Option<CoreAgentColor> {
    let digits = hex.trim_matches(['#', ' ']);
    if characters(digits).len() != 6 {
        return None;
    }
    // `Int(_:radix:)`: an optional sign, then hexadecimal digits that fit.
    let unsigned = digits.strip_prefix(['+', '-']).unwrap_or(digits);
    if unsigned.is_empty() || !unsigned.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let magnitude = i64::from_str_radix(unsigned, 16).ok()?;
    let value = if digits.starts_with('-') { -magnitude } else { magnitude };
    let channel = |shift: u32| ((value >> shift) & 0xFF) as f64 / 255.0;
    Some(CoreAgentColor { red: channel(16), green: channel(8), blue: channel(0) })
}

/// Presses an element `count` times with the events a person's click sends, for a page that is not drawn.
#[uniffi::export(name = "core_agent_click_script")]
pub fn click_script() -> String {
    r"function(count) {
  this.scrollIntoView({block: 'center', inline: 'center'});
  const r = this.getBoundingClientRect();
  const base = {bubbles: true, cancelable: true, composed: true, view: this.ownerDocument.defaultView,
    clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 0};
  const pointer = {pointerId: 1, pointerType: 'mouse', isPrimary: true};
  for (let i = 1; i <= count; i++) {
    this.dispatchEvent(new PointerEvent('pointerdown', {...base, ...pointer, buttons: 1, detail: i}));
    this.dispatchEvent(new MouseEvent('mousedown', {...base, buttons: 1, detail: i}));
    if (i === 1 && typeof this.focus === 'function') this.focus();
    this.dispatchEvent(new PointerEvent('pointerup', {...base, ...pointer, detail: i}));
    this.dispatchEvent(new MouseEvent('mouseup', {...base, detail: i}));
    // click() also runs what a click does by default: follows a link, toggles a check box.
    if (i === 1 && typeof this.click === 'function') this.click();
    else this.dispatchEvent(new MouseEvent('click', {...base, detail: i}));
  }
  if (count === 2) this.dispatchEvent(new MouseEvent('dblclick', {...base, detail: 2}));
  return true;
}"
    .to_owned()
}

/// Focuses a field and empties it, so typed text replaces what it held.
#[uniffi::export(name = "core_agent_clear_field_function")]
pub fn clear_field_function() -> String {
    // InsertText goes to the focused field. A non-editable target (e.g. an option)
    // can silently leave focus on the previous input, even after focus() succeeds.
    r"function(text) {
  const typed = this.localName === 'input';
  const editable = this.isContentEditable;
  const structured = typed && ['date','time','datetime-local','month','week','color','range'].includes(this.type);
  if (this.matches(':disabled') || this.readOnly || !(editable || this.localName === 'textarea' ||
      structured || (typed && ['text','password','number','email','url','tel','search'].includes(this.type))))
    throw new Error('Choose an editable field from form. For a list box use choose on its combobox.');
  this.focus();
  const check = () => {
    if (!this.isConnected || this.getRootNode().activeElement !== this)
      throw new Error('The field lost focus. Check form before filling it.');
  };
  check();
  if (structured) {
    const probe = this.cloneNode(false);
    probe.value = text;
    if (probe.value !== text) throw new Error('Invalid value for ' + this.type + ' field.');
    this.value = text;
    for (const name of ['input','change']) this.dispatchEvent(new Event(name, {bubbles: true}));
    return true;
  }
  if (editable) this.textContent = '';
  else this.value = '';
  this.dispatchEvent(new Event('input', {bubbles: true}));
  check();
  return false;
}"
    .to_owned()
}

#[uniffi::export(name = "core_agent_remove_labels_script")]
pub fn remove_labels_script() -> String {
    "document.getElementById('__openarc_refs')?.remove(), true".to_owned()
}

/// Draws each box from a JSON list of `{ref, x, y, width, height}` in viewport coordinates.
#[uniffi::export(name = "core_agent_show_labels_script")]
pub fn show_labels_script(boxes_json: String) -> String {
    format!(
        r"(() => {{
  document.getElementById('__openarc_refs')?.remove();
  const layer = document.createElement('div');
  layer.id = '__openarc_refs';
  layer.style.cssText = 'position:fixed;inset:0;z-index:2147483647;pointer-events:none';
  for (const b of {boxes_json}) {{
    const box = document.createElement('div');
    box.style.cssText = `position:absolute;left:${{b.x}}px;top:${{b.y}}px;width:${{b.width}}px;`
      + `height:${{b.height}}px;outline:2px solid #e5484d;box-sizing:border-box`;
    const label = document.createElement('span');
    label.textContent = b.ref;
    label.style.cssText = 'position:absolute;left:-2px;top:-16px;font:bold 11px/14px Menlo,monospace;'
      + 'color:#fff;background:#e5484d;padding:0 3px;border-radius:2px;white-space:nowrap';
    box.append(label);
    layer.append(box);
  }}
  document.documentElement.append(layer);
  return true;
}})()"
    )
}

/// `String(reflecting:)`: the text in quotes, with quotes, backslashes and control characters escaped.
fn swift_debug_literal(text: &str) -> String {
    let mut literal = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => literal.push_str("\\\""),
            '\\' => literal.push_str("\\\\"),
            '\0' => literal.push_str("\\0"),
            '\t' => literal.push_str("\\t"),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            control if control.is_control() => literal.push_str(&format!("\\u{{{:x}}}", u32::from(control))),
            other => literal.push(other),
        }
    }
    literal.push('"');
    literal
}

/// The outline from the page's own DOM, for an engine without DevTools' accessibility tree. The page keeps its
/// elements by ref in `window[store_key]`, so refs last as long as its document. `root` is a script expression
/// for the element a scoped outline starts at.
#[uniffi::export(name = "core_agent_page_outline_script")]
pub fn page_outline_script(store_key: String, interactive_only: bool, root: Option<String>) -> String {
    let interactive = INTERACTIVE_ROLES.iter().map(|role| format!("\"{role}\"")).collect::<Vec<_>>().join(",");
    let template = include_str!("agent_page_outline.js");
    template.replace("__INTERACTIVE__", &interactive).replace("__SENSITIVE__", &sensitive_selector())
        + &format!(
            "({}, {interactive_only}, {MAXIMUM_LENGTH}, {})",
            swift_debug_literal(&store_key),
            root.as_deref().unwrap_or("undefined")
        )
}

#[uniffi::export(name = "core_agent_maximum_length")]
pub fn maximum_length() -> u32 {
    MAXIMUM_LENGTH as u32
}

pub mod caller;
pub mod html_read;
pub mod input;
pub mod one_password;
pub mod report;
pub mod sessions;
pub mod ui;

#[cfg(test)]
mod fixture_tests;

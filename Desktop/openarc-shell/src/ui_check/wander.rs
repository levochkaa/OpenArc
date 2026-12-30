//! A walk through the interface that nobody wrote down: each step presses, drags or types into something that shows,
//! picked by a seed, and after it the window must still hold together ([`problem`]). The same seed walks the same way,
//! so a failure is played again by its number; the steps go to standard error as lines `openarc ui run` takes.
//!
//! `script/ui_journeys.py --wander` runs it, on Linux only: what a random press opens there reaches no person's desktop.

use std::time::Duration;

use serde_json::{Value, json};

use super::Check;

/// Keys a walk presses, the ones that open and close things more often.
const KEYS: &[&str] = &[
    "Escape",
    "Escape",
    "Escape",
    "Enter",
    "Tab",
    "Shift+Tab",
    "ArrowDown",
    "ArrowUp",
    "ArrowLeft",
    "ArrowRight",
    "Space",
    "Backspace",
    "Delete",
    "Mod+T",
    "Mod+T",
    "Mod+W",
    "Mod+Shift+T",
    "Mod+Z",
    "Mod+Shift+Z",
    "Mod+L",
    "Mod+F",
    "Mod+G",
    "Mod+S",
    "Mod+D",
    "Mod+R",
    "Mod+N",
    "Mod+Shift+N",
    "Mod+,",
    "Mod+A",
    "Mod+C",
    "Mod+V",
    "Mod+X",
    "Mod+1",
    "Mod+2",
    "Mod+9",
    "Mod+Shift+B",
    "Mod+Shift+C",
    "Mod+Shift+D",
    "Mod+Shift+K",
    "Mod+Plus",
    "Mod+-",
    "Mod+0",
    "Control+Tab",
    "Control+Shift+Tab",
    "Mod+Y",
    "Mod+J",
    "Mod+E",
    "Mod+O",
    "Mod+P",
    "F11",
    "Mod+BracketLeft",
];

/// What a walk types: addresses, searches, and what fields handle badly.
const TEXTS: &[&str] = &[
    "",
    " ",
    "openarc-check.localhost:8000/red.html",
    "openarc-check.localhost:8000/blue.html",
    "openarc-check.localhost:8000/long.html",
    "openarc://settings",
    "weather in tbilisi",
    "Привет, мир",
    "👨‍👩‍👧‍👦🏳️‍🌈",
    "שלום עולם",
    "e\u{301}e\u{301}",
    "javascript:alert(1)",
    "%E0%A4%A",
    "a very long name that goes on and on and on past the edge of every field there is in the window and then some more",
    "\u{202e}right to left",
    "\u{0}\u{7}",
    "12345678901234567890",
    "<b>\"quoted\"</b> & 'more'",
];

const PAGES: &[&str] = &["red", "green", "blue", "orange", "article", "long", "video", "audio"];

/// What moves has come to rest by then.
const REST: Duration = Duration::from_secs(2);

/// Controls a walk leaves alone: they end the app or the walk itself.
const LEFT_ALONE: &[&str] = &["browser.menu.quit"];
/// The same for the command bar's commands.
const COMMANDS_LEFT_ALONE: &[&str] = &["quit", "exit", "relaunch"];

/// Xorshift: enough for a walk, and the same on every system.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        // Neighbouring seeds must not start alike, and zero would never move.
        let mut dice = Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x2545_f491_4f6c_dd1d);
        dice.0 = dice.0.max(1);
        for _ in 0..8 {
            dice.below(2);
        }
        dice
    }

    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % count.max(1)
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        if from.is_empty() { None } else { from.get(self.below(from.len())) }
    }
}

/// A line of the outline that can be acted on.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    window: String,
    role: String,
    name: String,
    id: String,
    reference: String,
    disabled: bool,
    selected: bool,
}

/// Reads the outline: `  - button "New Tab" [ref=u8] [id=browser.sidebar.new-tab] [selected]`.
fn shown(outline: &str) -> Vec<Shown> {
    let mut window = String::new();
    let mut found = Vec::new();
    for line in outline.lines() {
        let Some(line) = line.trim_start().strip_prefix("- ") else { continue };
        let role = line.split(' ').next().unwrap_or_default().to_owned();
        let name = line.split_once(" \"").and_then(|(_, rest)| rest.split_once("\" [")).map_or("", |(name, _)| name);
        // What follows the name: a page's title may hold brackets too.
        let marks = line.rsplit_once("\" [").map_or(line, |(_, marks)| marks);
        let mark = |key: &str| {
            let start = marks.find(&format!("{key}="))? + key.len() + 1;
            marks[start..].split(']').next().map(str::to_owned)
        };
        let reference = mark("ref").unwrap_or_default();
        if role == "window" {
            window = reference;
            continue;
        }
        if reference.is_empty() {
            continue;
        }
        found.push(Shown {
            window: window.clone(),
            role,
            name: name.to_owned(),
            id: mark("id").unwrap_or_default(),
            reference,
            disabled: marks.contains("disabled]"),
            selected: marks.contains("selected]") && !marks.contains("not-selected]"),
        });
    }
    found
}

/// What must hold whatever was pressed; `None` when it does.
fn problem(outline: &str, controls: &[Shown]) -> Option<String> {
    if outline.contains("NaN") {
        return Some("a control's value is NaN".into());
    }
    let mut windows: Vec<&str> = controls.iter().map(|control| control.window.as_str()).collect();
    windows.dedup();
    for window in windows {
        let ids = |start: &'static str| {
            controls.iter().filter(move |control| control.window == window && control.id.starts_with(start))
        };
        let mut tabs: Vec<&str> = ids("browser.sidebar.tab.").map(|control| control.id.as_str()).collect();
        let count = tabs.len();
        tabs.sort_unstable();
        tabs.dedup();
        if tabs.len() != count {
            return Some(format!("a tab has two rows in {window}"));
        }
        let spaces = ids("browser.sidebar.select-space.").filter(|control| control.selected).count();
        if ids("browser.sidebar.select-space.").count() > 0 && spaces != 1 {
            return Some(format!("{spaces} Spaces are selected in {window}"));
        }
    }
    None
}

/// Walks `count` steps from `seed`; the number of steps, or what went wrong and at which.
pub(super) fn walk(check: &mut Check, seed: u64, count: usize) -> Result<usize, String> {
    let mut dice = Dice::new(seed);
    for page in ["red", "green", "long"] {
        let url = format!("http://openarc-check.localhost:8000/{page}.html");
        check.request("open", json!({"url": url}))?;
    }
    let mut commands: Vec<String> = Vec::new();
    for number in 1..=count {
        if number % 20 == 1 {
            commands = available_commands(check)?;
        }
        let mut outline = check.outline()?;
        let mut controls = shown(&outline);
        if problem(&outline, &controls).is_some() {
            // A row on its way from one list to another is in both for a moment.
            check.wait(REST);
            outline = check.outline()?;
            controls = shown(&outline);
            if let Some(problem) = problem(&outline, &controls) {
                return Err(format!("seed {seed}, before step {number}: {problem}"));
            }
        }
        let free: Vec<&Shown> =
            controls.iter().filter(|control| !control.disabled && !LEFT_ALONE.contains(&control.id.as_str())).collect();
        let (method, params, line) = step(&mut dice, &free, &commands);
        eprintln!("{line}");
        // A refusal is an answer: what covers the control, that it went away, or that it is the person's.
        if let Err(error) = check.request(method, params)
            && error.starts_with("no answer")
        {
            return Err(format!("seed {seed}, step {number}, {line}: {error}"));
        }
        if number % 25 == 0 {
            let unnamed = check.request("ui.coverage", json!({}))?;
            if unnamed["unnamed"].as_u64().is_some_and(|count| count > 0) {
                return Err(format!("seed {seed}, step {number}: no role or name: {}", unnamed["list"]));
            }
        }
    }
    // Escape leads out of whatever is open, in the end to a window that takes a new tab.
    for _ in 0..12 {
        check.request("ui.press", json!({"key": "Escape"})).ok();
    }
    check.wait(REST);
    // Escape goes to the window in front, so a panel there does not take it. One behind waits for its own window.
    let outline = check.outline()?;
    if let Some(panel) = outline.lines().find(|line| line.contains("[ref=p") && line.ends_with("[front]")) {
        return Err(format!("seed {seed}: Escape leaves {} open", panel.trim_start_matches("- ")));
    }
    Ok(count)
}

/// The commands the front window takes now.
fn available_commands(check: &mut Check) -> Result<Vec<String>, String> {
    // None without a browser window.
    let listed = check.request("commands", json!({})).unwrap_or_default();
    let listed = listed.as_array().cloned().unwrap_or_default();
    let available = listed.iter().filter(|command| command["available"] == true);
    let ids = available.filter_map(|command| command["id"].as_str());
    Ok(ids.filter(|id| !COMMANDS_LEFT_ALONE.contains(id)).map(str::to_owned).collect())
}

/// One thing to do: the request, and the same as a line of a journey.
fn step(dice: &mut Dice, controls: &[&Shown], commands: &[String]) -> (&'static str, Value, String) {
    let named = |control: &Shown| {
        if control.id.is_empty() { format!("'{} \"{}\"'", control.role, control.name) } else { control.id.clone() }
    };
    let on = |control: &Shown| json!({"target": format!("@{}", control.reference), "window": control.window});
    let kind = dice.below(100);
    let control = dice.pick(controls).copied();
    match (kind, control) {
        (0..55, Some(control)) => ("ui.click", on(control), format!("click {}", named(control))),
        (55..62, Some(control)) => ("ui.rclick", on(control), format!("rclick {}", named(control))),
        (62..65, Some(control)) => ("ui.dblclick", on(control), format!("dblclick {}", named(control))),
        (65..70, Some(control)) => ("ui.hover", on(control), format!("hover {}", named(control))),
        (70..75, Some(control)) => {
            let same: Vec<&&Shown> = controls.iter().filter(|other| other.window == control.window).collect();
            let to = dice.pick(&same).map_or(control, |other| **other);
            let mut params = on(control);
            params["to"] = format!("@{}", to.reference).into();
            ("ui.drag", params, format!("drag {} {}", named(control), named(to)))
        }
        (75..81, _) => {
            let fields: Vec<&&Shown> = controls.iter().filter(|field| field.role == "textbox").collect();
            let text = dice.pick(TEXTS).copied().unwrap_or_default();
            match dice.pick(&fields) {
                Some(field) => {
                    let mut params = on(field);
                    params["text"] = text.into();
                    ("ui.fill", params, format!("fill {} {text:?}", named(field)))
                }
                None => ("ui.press", json!({"key": "Mod+T"}), "press Mod+T".into()),
            }
        }
        (81..83, _) => {
            let (width, height) = (400 + dice.below(1600), 300 + dice.below(1000));
            ("ui.resize", json!({"size": [width, height]}), format!("resize {width},{height}"))
        }
        (83..86, _) => {
            let page = dice.pick(PAGES).copied().unwrap_or("red");
            let url = format!("http://openarc-check.localhost:8000/{page}.html");
            ("open", json!({"url": url}), format!("openarc open {{site}}/{page}.html"))
        }
        (86..92, _) if !commands.is_empty() => {
            let command = dice.pick(commands).cloned().unwrap_or_default();
            ("command", json!({"id": command}), format!("openarc command {command}"))
        }
        _ => {
            let key = dice.pick(KEYS).copied().unwrap_or("Escape");
            ("ui.press", json!({"key": key}), format!("press {key}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTLINE: &str = r#"- window "Red" [ref=w1] [front]
  - button "Go back" [ref=u3] [id=browser.site.back] [disabled]
  - list "Tabs"
    - button "Say "hi" [now]" [ref=u4] [id=browser.sidebar.tab.A] [selected]
  - splitter [ref=u5] [id=browser.sidebar.resize] value="228"
- window "Settings" [ref=w2]
  - button "Close" [ref=u6]"#;

    #[test]
    fn the_outline_reads_back_as_controls() {
        let found = shown(OUTLINE);
        assert_eq!(
            found.iter().map(|control| control.reference.as_str()).collect::<Vec<_>>(),
            ["u3", "u4", "u5", "u6"]
        );
        assert!(found[0].disabled && !found[0].selected);
        assert!(found[1].selected);
        assert_eq!(found[1].id, "browser.sidebar.tab.A");
        assert_eq!(found[2].id, "browser.sidebar.resize");
        assert_eq!((found[3].window.as_str(), found[3].name.as_str()), ("w2", "Close"));
    }

    #[test]
    fn a_tab_with_two_rows_is_a_problem() {
        let row = "- window \"Red\" [ref=w1]\n  - button \"A\" [ref=u1] [id=browser.sidebar.tab.A]";
        assert_eq!(problem(row, &shown(row)), None);
        let twice = format!("{row}\n  - button \"A\" [ref=u2] [id=browser.sidebar.tab.A]");
        assert!(problem(&twice, &shown(&twice)).is_some());
    }

    #[test]
    fn a_seed_always_walks_the_same_way() {
        let rolls = |seed| {
            let mut dice = Dice::new(seed);
            (0..20).map(|_| dice.below(100)).collect::<Vec<_>>()
        };
        assert_eq!(rolls(7), rolls(7));
        assert_ne!(rolls(7), rolls(8));
        assert_ne!(rolls(0), rolls(1));
    }
}
